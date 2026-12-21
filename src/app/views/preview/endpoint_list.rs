//! Virtualized endpoint sidebar rendered via `uniform_list` so specs with
//! thousands of endpoints stay responsive without manual pagination.

use std::rc::Rc;

use super::super::*;

#[derive(Clone)]
enum EndpointRow {
    Tag {
        tag: String,
        count: usize,
        collapsed: bool,
    },
    TagDocs {
        tag: String,
        url: String,
    },
    Operation {
        index: usize,
        method: String,
        path: String,
        label: String,
        deprecated: bool,
        selected: bool,
    },
}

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
        let compact_rows = self.settings.compact_rows;
        let list_row_height = if compact_rows { 26. } else { 30. };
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

        let root_workspace = cx.entity();
        let header = clickable_row(
            format!("endpoint-list-root-{document_id}"),
            ui_text(&ui_language, "Collapse or expand all tags"),
            theme,
            Some(theme.list_hover),
            move |_window, cx| {
                let _ = root_workspace.update(cx, |this, cx| {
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
                });
            },
        )
        .w_full()
        .items_center()
        .gap_1()
        .px_2()
        .py_1p5()
        .rounded(theme.radius)
        .aria_expanded(!all_collapsed)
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
                    .font_features(tabular_numbers())
                    .text_color(muted_foreground)
                    .child(format!("{}", operations.len())),
            );

        let mut rows: Vec<EndpointRow> = Vec::new();
        for (tag, indices) in tagged_operations {
            let collapsed = collapsed_tags.contains(&tag) && filter.is_empty();
            rows.push(EndpointRow::Tag {
                tag: tag.clone(),
                count: indices.len(),
                collapsed,
            });
            if !collapsed {
                if let Some(url) = tag_external_docs.get(&tag).cloned() {
                    rows.push(EndpointRow::TagDocs {
                        tag: tag.clone(),
                        url,
                    });
                }
                for index in indices {
                    let operation = &operations[index];
                    let label = if operation.summary.is_empty() {
                        operation.path.clone()
                    } else {
                        operation.summary.clone()
                    };
                    rows.push(EndpointRow::Operation {
                        index,
                        method: operation.method.clone(),
                        path: operation.path.clone(),
                        label,
                        deprecated: operation.deprecated,
                        selected: index == current_index,
                    });
                }
            }
        }

        let body: AnyElement = if operations.is_empty() {
            div()
                .flex_1()
                .min_h_0()
                .p_2()
                .child(
                    h_flex()
                        .items_start()
                        .gap_2()
                        .p_2()
                        .text_sm()
                        .text_color(muted_foreground)
                        .child(Icon::new(assets::IconName::FileX).flex_none().small())
                        .child(div().child(ui_text(&ui_language, "No endpoints documented"))),
                )
                .into_any_element()
        } else if rows.is_empty() {
            div()
                .flex_1()
                .min_h_0()
                .p_2()
                .child(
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
                )
                .into_any_element()
        } else {
            let rows = Rc::new(rows);
            let row_count = rows.len();
            let workspace = cx.entity();
            let row_language = ui_language.clone();
            let list = uniform_list(
                format!("endpoint-virtual-list-{document_id}"),
                row_count,
                move |range, _window, cx| {
                    let theme = cx.theme();
                    let muted_foreground = theme.muted_foreground;
                    range
                        .map(|row_idx| match &rows[row_idx] {
                            EndpointRow::Tag {
                                tag,
                                count,
                                collapsed,
                            } => {
                                let tag_workspace = workspace.clone();
                                let activation_tag = tag.clone();
                                let collapsed = *collapsed;
                                clickable_row(
                                    format!("endpoint-tag-{document_id}-{tag}"),
                                    ui_text(&row_language, "Toggle tag"),
                                    theme,
                                    Some(theme.list_hover),
                                    move |_window, cx| {
                                        let _ = tag_workspace.update(cx, |this, cx| {
                                            this.toggle_tag(document_id, &activation_tag, cx);
                                        });
                                    },
                                )
                                .w_full()
                                .h(px(list_row_height))
                                .items_center()
                                .gap_1()
                                .px_2()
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
                                        .font_features(tabular_numbers())
                                        .text_color(muted_foreground)
                                        .child(format!("{count}")),
                                )
                                .into_any_element()
                            }
                            EndpointRow::TagDocs { tag, url } => {
                                let url = url.clone();
                                h_flex()
                                    .w_full()
                                    .h(px(list_row_height))
                                    .items_center()
                                    .px_2()
                                    .child(
                                        Button::new(format!(
                                            "tag-external-docs-{document_id}-{tag}"
                                        ))
                                        .icon(assets::IconName::ExternalLink)
                                        .label(ui_text(&row_language, "External docs"))
                                        .ghost()
                                        .small()
                                        .on_click(move |_, _, cx| cx.open_url(&url)),
                                    )
                                    .into_any_element()
                            }
                            EndpointRow::Operation {
                                index,
                                method,
                                path,
                                label,
                                deprecated,
                                selected,
                            } => {
                                let index = *index;
                                let selected = *selected;
                                let deprecated = *deprecated;
                                let method_str = method.clone();
                                let row_label = format!("{method} {path}");
                                let endpoint_workspace = workspace.clone();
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
                                .h(px(list_row_height))
                                .items_center()
                                .gap_2()
                                .pl_6()
                                .pr_2()
                                .rounded(theme.radius)
                                .bg(if selected {
                                    // gpui-component clamps list.active to 20%
                                    // alpha, which leaves the selected row
                                    // almost indistinguishable from the
                                    // sidebar. Use the authored surface.
                                    theme.list_active.alpha(1.0)
                                } else {
                                    theme.transparent
                                })
                                .when(selected, |this| {
                                    this.border_l_2()
                                        .border_color(method_color(&method_str, theme))
                                })
                                .child(
                                    div()
                                        .flex_none()
                                        .min_w(px(52.))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(method_color(&method_str, theme))
                                        .child(method_str),
                                )
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .flex_none()
                                                .max_w(px(140.))
                                                .truncate()
                                                .font_family(theme.mono_font_family.clone())
                                                .text_xs()
                                                .text_color(if deprecated {
                                                    muted_foreground
                                                } else {
                                                    theme.foreground
                                                })
                                                .when(selected, |this| {
                                                    this.font_weight(FontWeight::SEMIBOLD)
                                                })
                                                .when(deprecated, |this| this.line_through())
                                                .child(path.clone()),
                                        )
                                        .when(label != path && !label.is_empty(), |this| {
                                            this.child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_xs()
                                                    .text_color(muted_foreground)
                                                    .child(label.clone()),
                                            )
                                        }),
                                )
                                .into_any_element()
                            }
                        })
                        .collect()
                },
            )
            .track_scroll(&self.endpoint_list_scroll_handle)
            .size_full()
            .p_2();
            div().flex_1().min_h_0().w_full().child(list).into_any_element()
        };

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
            .child(body)
            .into_any_element()
    }
}
