//! Component schemas explorer with cycle-safe tree expansion and operation cross-references.

use super::super::*;

impl Workspace {
    pub(crate) fn render_schemas_section(
        &mut self,
        pending_scroll: Option<&PreviewScrollTarget>,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Option<usize>) {
        let document_id = self
            .active()
            .map(|document| document.id)
            .unwrap_or_default();
        let document = self
            .documents
            .iter()
            .find(|document| document.id == document_id);
        let api_info = document.and_then(|document| document.api_info.clone());
        let operations = document
            .map(|document| document.operations.clone())
            .unwrap_or_default();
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
        let filter_value = self.schema_filter.read(cx).value().to_string();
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
                            .child(div().text_sm().text_color(muted_foreground).child(format!(
                                "{} {}",
                                api_info.schemas.len(),
                                ui_text(
                                    &self.settings.ui_language,
                                    "total · read-only definitions"
                                )
                            ))),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1()
                            .child(
                                Input::new(&self.schema_filter).flex_1().aria_label(ui_text(
                                    &self.settings.ui_language,
                                    "Search schemas",
                                )),
                            )
                            .when(!filter_value.trim().is_empty(), |this| {
                                this.child(
                                    Button::new("clear-schema-filter")
                                        .label(ui_text(&self.settings.ui_language, "Clear search"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.schema_filter.update(cx, |state, cx| {
                                                state.set_value(String::new(), window, cx);
                                            });
                                            cx.notify();
                                        })),
                                )
                            }),
                    )
                    .child(div().text_xs().text_color(muted_foreground).child(ui_text(
                        &self.settings.ui_language,
                        "Search schema names to find definitions and references.",
                    )))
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
            let mut schema_usages: HashMap<String, Vec<usize>> = HashMap::new();
            for (operation_index, operation) in operations.iter().enumerate() {
                for referenced_schema in api::operation_schema_references(operation) {
                    schema_usages
                        .entry(referenced_schema)
                        .or_default()
                        .push(operation_index);
                }
            }
            items.push(
                div()
                    .flex_none()
                    .w_full()
                    .text_sm()
                    .text_color(muted_foreground)
                    .child(format!(
                        "{} {} {} {} {}{}",
                        ui_text(&self.settings.ui_language, "Showing"),
                        visible_schema_count,
                        ui_text(&self.settings.ui_language, "of"),
                        matching_schemas.len(),
                        ui_text(&self.settings.ui_language, "matching schemas"),
                        if filter.is_empty() && matching_schemas.len() > schema_display_limit {
                            format!(
                                " · {}",
                                ui_text(&self.settings.ui_language, "filter to reveal any schema")
                            )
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
                                this.schema_filter.update(cx, |state, cx| {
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
                    .get(name)
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let (lines, node_keys) = if is_collapsed {
                    (Vec::new(), Vec::new())
                } else {
                    let lines = api::schema_lines(name, schema, &api_info.schemas);
                    let node_keys = lines
                        .iter()
                        .enumerate()
                        .filter(|(index, _)| schema_node_has_children(&lines, *index))
                        .map(|(index, _)| format!("{name}:{index}"))
                        .collect::<Vec<_>>();
                    (lines, node_keys)
                };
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
                let action_word = ui_text(
                    &self.settings.ui_language,
                    if is_collapsed { "Expand" } else { "Collapse" },
                );
                let toggle_aria = ui_text_with(
                    &self.settings.ui_language,
                    "{action} schema {name}{focused}",
                    &[
                        ("{action}", &action_word),
                        ("{name}", name),
                        ("{focused}", &focused_fragment),
                    ],
                );
                let toggle_tooltip = ui_text_with(
                    &self.settings.ui_language,
                    "{action} schema {name}",
                    &[("{action}", &action_word), ("{name}", name)],
                );
                let toggle_workspace = cx.entity();
                let header_row = clickable_row(
                    format!("schema-toggle-{document_id}-{name}"),
                    toggle_aria,
                    cx.theme(),
                    Some(cx.theme().list_hover),
                    move |_window, cx| {
                        toggle_workspace.update(cx, |this, cx| {
                            if let Some(document) = this
                                .documents
                                .iter_mut()
                                .find(|document| document.id == document_id)
                                && !document.collapsed_schemas.remove(&schema_name)
                            {
                                document.collapsed_schemas.insert(schema_name.clone());
                            }
                            cx.notify();
                        });
                    },
                )
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .px_2p5()
                .py_1p5()
                .rounded(cx.theme().radius)
                .aria_expanded(!is_collapsed)
                .aria_selected(is_focused)
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(toggle_tooltip.clone())
                        .build(window, cx)
                })
                .child(
                    Icon::new(if is_collapsed {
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
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.clone()),
                );
                let mut schema_card = panel_card(cx.theme())
                    .w_full()
                    .border_color(if is_focused {
                        cx.theme().blue
                    } else {
                        cx.theme().border
                    })
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_1()
                            .child(header_row)
                            .child({
                                let jump_schema = name.clone();
                                let ref_pointer = format!("#/components/schemas/{name}");
                                h_flex()
                                    .flex_none()
                                    .items_center()
                                    .gap_0p5()
                                    .pr_1()
                                    .child(
                                        Clipboard::new(format!(
                                            "copy-schema-ref-{document_id}-{name}"
                                        ))
                                        .label(ui_text(&self.settings.ui_language, "Copy $ref"))
                                        .value(ref_pointer),
                                    )
                                    .child(
                                        Button::new(format!(
                                            "jump-schema-source-{document_id}-{name}"
                                        ))
                                        .icon(assets::IconName::FileCode)
                                        .ghost()
                                        .small()
                                        .tooltip(ui_text(
                                            &self.settings.ui_language,
                                            "Jump to source",
                                        ))
                                        .accessibility_label(ui_text(
                                            &self.settings.ui_language,
                                            "Jump to source",
                                        ))
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                this.jump_to_schema_source(
                                                    document_id,
                                                    &jump_schema,
                                                    window,
                                                    cx,
                                                );
                                            }),
                                        ),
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
                    const USED_BY_CAP: usize = 3;
                    let used_by_key = (document_id, name.clone());
                    let used_by_expanded = self.expanded_used_by_schemas.contains(&used_by_key);
                    let visible_refs: &[usize] = if used_by_expanded {
                        referring_operations
                    } else {
                        &referring_operations[..referring_operations.len().min(USED_BY_CAP)]
                    };
                    let remaining = referring_operations
                        .len()
                        .saturating_sub(visible_refs.len());
                    schema_card = schema_card.child(
                        v_flex()
                            .w_full()
                            .gap_1()
                            .px_2()
                            .pt_1()
                            .pb_1()
                            .border_b_1()
                            .border_color(cx.theme().border.opacity(opacity::BORDER_SUBTLE))
                            .children(visible_refs.iter().map(|operation_index| {
                                let operation = &operations[*operation_index];
                                let label = ui_text_with(
                                    &self.settings.ui_language,
                                    "Used by {method} {path}",
                                    &[("{method}", &operation.method), ("{path}", &operation.path)],
                                );
                                let operation_index = *operation_index;
                                let op_workspace = cx.entity();
                                clickable_row(
                                    format!("schema-use-{document_id}-{name}-{operation_index}"),
                                    label.clone(),
                                    cx.theme(),
                                    Some(cx.theme().list_hover),
                                    move |window, cx| {
                                        op_workspace.update(cx, |this, cx| {
                                            this.navigate_to_referring_operation(
                                                document_id,
                                                operation_index,
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                )
                                .w_full()
                                .items_center()
                                .gap_2()
                                .px_1p5()
                                .py_0p5()
                                .rounded(cx.theme().radius)
                                .child(method_badge(&operation.method, cx.theme()))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_xs()
                                        .text_color(muted_foreground)
                                        .child(operation.path.clone()),
                                )
                            }))
                            .when(referring_operations.len() > USED_BY_CAP, |this| {
                                let toggle_key = used_by_key.clone();
                                let toggle_label = if used_by_expanded {
                                    ui_text(&self.settings.ui_language, "Show fewer")
                                } else {
                                    ui_text_with(
                                        &self.settings.ui_language,
                                        "Show {count} more",
                                        &[("{count}", &remaining.to_string())],
                                    )
                                };
                                this.child(
                                    Button::new(format!(
                                        "schema-used-by-toggle-{document_id}-{name}"
                                    ))
                                    .label(toggle_label)
                                    .ghost()
                                    .xsmall()
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            if !this.expanded_used_by_schemas.remove(&toggle_key) {
                                                this.expanded_used_by_schemas
                                                    .insert(toggle_key.clone());
                                            }
                                            cx.notify();
                                        },
                                    )),
                                )
                            }),
                    );
                }
                if !is_collapsed {
                    let schema_line_hover = cx.theme().list_hover;
                    let schema_line_radius = cx.theme().radius;
                    let guide_color = cx.theme().border.opacity(opacity::BORDER_SUBTLE);
                    let truncated_schema = lines.len() >= 250;
                    let visible_lines =
                        visible_schema_tree_lines(name, &lines, &collapsed_schema_nodes);
                    schema_card = schema_card.child(
                        v_flex()
                            .w_full()
                            .p_2()
                            .bg(cx.theme().background)
                            .overflow_x_scrollbar()
                            .children(visible_lines.into_iter().map(|(line_index, line, has_children, node_collapsed)| {
                                let node_key = format!("{name}:{line_index}");
                                let depth = crate::ui::schema_line_depth(&line);
                                let disclosure = if has_children {
                                    let toggle_key = node_key.clone();
                                    let toggle_ws = cx.entity();
                                    let toggle_aria = ui_text(
                                        &self.settings.ui_language,
                                        if node_collapsed { "Expand" } else { "Collapse" },
                                    );
                                    clickable_row(
                                        format!("schema-node-{document_id}-{name}-{line_index}"),
                                        toggle_aria,
                                        cx.theme(),
                                        Some(schema_line_hover),
                                        move |_, cx| {
                                            toggle_ws.update(cx, |this, cx| {
                                                this.toggle_schema_node(document_id, toggle_key.clone(), cx);
                                            });
                                        },
                                    )
                                    .flex_none()
                                    .w(px(18.))
                                    .h(px(18.))
                                    .items_center()
                                    .justify_center()
                                    .rounded(schema_line_radius)
                                    .child(
                                        Icon::new(if node_collapsed {
                                            assets::IconName::ChevronRight
                                        } else {
                                            assets::IconName::ChevronDown
                                        })
                                        .xsmall()
                                        .text_color(muted_foreground),
                                    )
                                    .into_any_element()
                                } else {
                                    div().flex_none().w(px(18.)).into_any_element()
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
                                            .xsmall()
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
                                                                workspace.update(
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
                                        crate::ui::schema_code_line_content(line, cx.theme())
                                    }
                                } else {
                                    crate::ui::schema_code_line_content(line, cx.theme())
                                };
                                let mut row = h_flex()
                                    .w_full()
                                    .items_center()
                                    .px_1()
                                    .rounded(schema_line_radius)
                                    .hover(|this| this.bg(schema_line_hover));
                                for _ in 0..depth {
                                    row = row.child(
                                        div()
                                            .flex_none()
                                            .w(px(space::MD))
                                            .h(px(20.))
                                            .border_l_1()
                                            .border_color(guide_color),
                                    );
                                }
                                row.child(disclosure).child(line_content)
                            }))
                            .when(truncated_schema, |this| {
                                this.child(
                                    div()
                                        .mt_1()
                                        .px_2()
                                        .py_1()
                                        .rounded(schema_line_radius)
                                        .bg(cx.theme().muted)
                                        .text_xs()
                                        .text_color(muted_foreground)
                                        .child(ui_text(
                                            &self.settings.ui_language,
                                            "Large schema preview truncated at 250 lines — open in editor to view full definition.",
                                        )),
                                )
                            }),
                    );
                }
                if matches!(pending_scroll, Some(PreviewScrollTarget::Schema(target)) if target == name)
                {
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
                        ui_text(
                            &self.settings.ui_language,
                            "Schemas are available when this document is recognized as OpenAPI.",
                        ),
                        Vec::new(),
                        cx.theme(),
                    ))
                    .into_any_element(),
            );
        }
        (items, scroll_target)
    }
}
