//! Request tab right pane: Response body (Pretty/Raw), Headers, OpenAPI Contract check, and Timeline.

use super::super::*;
use super::RequestResponsePaneProps;

impl Workspace {
    pub(super) fn render_request_response_pane(
        &mut self,
        props: RequestResponsePaneProps,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let RequestResponsePaneProps {
            tab_id,
            ui_language,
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
            is_grpc,
            sse_streaming,
            sse_events,
            sse_truncated,
        } = props;
        let background = cx.theme().background;
        let border = cx.theme().border;
        let muted_bg = cx.theme().muted;
        let muted_foreground = cx.theme().muted_foreground;
        let mono_font = cx.theme().mono_font_family.clone();
        let workspace = cx.entity();

            let contract_issue_count = tab_contract_report
                .as_ref()
                .map(|r| r.issues.len())
                .unwrap_or(0);
            let mut response_tabs = h_flex().items_end().gap_1();
            for (tab_section, label, badge) in [
                (
                    RequestResponseSection::Response,
                    ui_text(&ui_language, "Response"),
                    None,
                ),
                (
                    RequestResponseSection::Headers,
                    format!(
                        "{} {}",
                        ui_text(&ui_language, "Headers"),
                        header_pairs.len()
                    ),
                    None,
                ),
                (
                    RequestResponseSection::Contract,
                    ui_text(&ui_language, "Contract"),
                    tab_contract_report.as_ref().map(|_| {
                        if contract_issue_count == 0 {
                            ("✓".to_string(), cx.theme().green)
                        } else {
                            (contract_issue_count.to_string(), cx.theme().yellow)
                        }
                    }),
                ),
                (
                    RequestResponseSection::Timeline,
                    ui_text(&ui_language, "Timeline"),
                    None,
                ),
            ]
            .into_iter()
            .filter(|(tab_section, _, _)| {
                // gRPC responses are decoded from the method descriptor; there is no
                // OpenAPI contract to check them against.
                !is_grpc || *tab_section != RequestResponseSection::Contract
            }) {
                let selected_section = response_section == tab_section;
                let tab_ws = workspace.clone();
                let mut tab_el = pane_tab(
                    format!("request-response-section-{tab_id}-{tab_section:?}"),
                    label,
                    selected_section,
                    cx.theme(),
                    move |_, cx| {
                        let _ = tab_ws.update(cx, |this, cx| {
                            if let Some(tab) =
                                this.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
                            {
                                tab.response_section = tab_section;
                            }
                            cx.notify();
                        });
                    },
                );
                if let Some((badge_text, badge_color)) = badge {
                    tab_el = tab_el.gap_1p5().child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_full()
                            .bg(badge_color.opacity(0.16))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .font_features(tabular_numbers())
                            .text_color(badge_color)
                            .child(badge_text),
                    );
                }
                response_tabs = response_tabs.child(tab_el);
            }
            let response_header_right = h_flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .pb_1p5()
                .when(is_sse, |this| {
                    let count = sse_events.len();
                    let label = if sse_streaming {
                        format!("SSE · {count} event{}", if count == 1 { "" } else { "s" })
                    } else {
                        format!("SSE done · {count} event{}", if count == 1 { "" } else { "s" })
                    };
                    let color = if sse_streaming {
                        cx.theme().blue
                    } else {
                        cx.theme().green
                    };
                    this.child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(color.opacity(0.14))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color)
                            .when(sse_streaming, |row| {
                                row.child(
                                    Icon::new(assets::IconName::LoaderCircle)
                                        .xsmall()
                                        .text_color(color),
                                )
                            })
                            .child(label),
                    )
                    .when(sse_streaming, |row| {
                        row.child(
                            Button::new(format!("sse-stop-{tab_id}"))
                                .label(ui_text(&ui_language, "Stop"))
                                .danger()
                                .small()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.cancel_request_tab(tab_id, cx);
                                })),
                        )
                    })
                })
                .child(response_status_chips(&parsed, cx.theme(), muted_bg, true));
            let response_header = h_flex()
                .w_full()
                .flex_wrap()
                .items_end()
                .justify_between()
                .gap_x_2()
                .gap_y_1()
                .px_3()
                .pt_1p5()
                .border_b_1()
                .border_color(border)
                .bg(muted_bg)
                .child(response_tabs)
                .child(response_header_right);

            let response_content: AnyElement = if pending && !is_sse {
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
                            // Keep the variant tint and border, but paint the
                            // copy with the accent text color.
                            .text_color(cx.theme().yellow)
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
                                // Keep the variant tint and border, but paint
                                // the copy with the accent text color.
                                .text_color(cx.theme().red)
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
                                            .child({
                                                let chip_workspace = workspace.clone();
                                                selectable_chip(
                                                    format!("response-pretty-{tab_id}"),
                                                    if is_sse {
                                                        ui_text(&ui_language, "Events")
                                                    } else {
                                                        ui_text(&ui_language, "Pretty")
                                                    },
                                                    response_view == ResponseBodyView::Pretty,
                                                    cx.theme(),
                                                    move |_, cx| {
                                                        let _ = chip_workspace.update(cx, |this, cx| {
                                                            if let Some(tab) = this
                                                                .request_tabs
                                                                .iter_mut()
                                                                .find(|tab| tab.id == tab_id)
                                                            {
                                                                tab.response_view = ResponseBodyView::Pretty;
                                                            }
                                                            cx.notify();
                                                        });
                                                    },
                                                )
                                            })
                                            .child({
                                                let chip_workspace = workspace.clone();
                                                selectable_chip(
                                                    format!("response-raw-{tab_id}"),
                                                    ui_text(&ui_language, "Raw"),
                                                    response_view == ResponseBodyView::Raw,
                                                    cx.theme(),
                                                    move |_, cx| {
                                                        let _ = chip_workspace.update(cx, |this, cx| {
                                                            if let Some(tab) = this
                                                                .request_tabs
                                                                .iter_mut()
                                                                .find(|tab| tab.id == tab_id)
                                                            {
                                                                tab.response_view = ResponseBodyView::Raw;
                                                            }
                                                            cx.notify();
                                                        });
                                                    },
                                                )
                                            })
                                            .when(
                                                !is_sse
                                                    && (body_text.trim_start().starts_with('{')
                                                        || body_text.trim_start().starts_with('[')),
                                                |this| {
                                                    let chip_workspace = workspace.clone();
                                                    this.child(selectable_chip(
                                                        format!("response-tree-{tab_id}"),
                                                        ui_text(&ui_language, "Tree"),
                                                        response_view == ResponseBodyView::Tree,
                                                        cx.theme(),
                                                        move |_, cx| {
                                                            let _ = chip_workspace.update(cx, |this, cx| {
                                                                if let Some(tab) = this
                                                                    .request_tabs
                                                                    .iter_mut()
                                                                    .find(|tab| tab.id == tab_id)
                                                                {
                                                                    tab.response_view = ResponseBodyView::Tree;
                                                                }
                                                                cx.notify();
                                                            });
                                                        },
                                                    ))
                                                },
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
                                            .child({
                                                let copy_ws = workspace.clone();
                                                let copy_body = body_text.clone();
                                                let copy_full = result_text.clone();
                                                let copy_headers = headers_text.clone();
                                                let copy_lang = ui_language.clone();
                                                Button::new(format!("copy-request-response-menu-{tab_id}"))
                                                    .icon(assets::IconName::Copy)
                                                    .label(ui_text(&ui_language, "Copy"))
                                                    .ghost()
                                                    .small()
                                                    .dropdown_caret(true)
                                                    .tooltip(ui_text(&ui_language, "Copy response"))
                                                    .accessibility_label(ui_text(&ui_language, "Copy response"))
                                                    .dropdown_menu_with_anchor(
                                                        Anchor::TopRight,
                                                        move |menu, _, _| {
                                                            let ws_body = copy_ws.clone();
                                                            let body_val = copy_body.clone();
                                                            let ws_full = copy_ws.clone();
                                                            let full_val = copy_full.clone();
                                                            let menu = menu
                                                                .item(
                                                                    PopupMenuItem::new(ui_text(
                                                                        &copy_lang,
                                                                        "Copy response body",
                                                                    ))
                                                                    .on_click(move |_, _, app| {
                                                                        app.write_to_clipboard(
                                                                            ClipboardItem::new_string(
                                                                                body_val.clone(),
                                                                            ),
                                                                        );
                                                                        let _ = ws_body.update(app, |this, cx| {
                                                                            this.status = ui_text(
                                                                                &this.settings.ui_language,
                                                                                "Copied response body",
                                                                            );
                                                                            cx.notify();
                                                                        });
                                                                    }),
                                                                )
                                                                .item(
                                                                    PopupMenuItem::new(ui_text(
                                                                        &copy_lang,
                                                                        "Copy response",
                                                                    ))
                                                                    .on_click(move |_, _, app| {
                                                                        app.write_to_clipboard(
                                                                            ClipboardItem::new_string(
                                                                                full_val.clone(),
                                                                            ),
                                                                        );
                                                                        let _ = ws_full.update(app, |this, cx| {
                                                                            this.status = ui_text(
                                                                                &this.settings.ui_language,
                                                                                "Copied response",
                                                                            );
                                                                            cx.notify();
                                                                        });
                                                                    }),
                                                                );
                                                            if copy_headers.trim().is_empty() {
                                                                menu
                                                            } else {
                                                                let ws_hdrs = copy_ws.clone();
                                                                let hdrs_val = copy_headers.clone();
                                                                menu.item(
                                                                    PopupMenuItem::new(ui_text(
                                                                        &copy_lang,
                                                                        "Copy headers",
                                                                    ))
                                                                    .on_click(move |_, _, app| {
                                                                        app.write_to_clipboard(
                                                                            ClipboardItem::new_string(
                                                                                hdrs_val.clone(),
                                                                            ),
                                                                        );
                                                                        let _ = ws_hdrs.update(app, |this, cx| {
                                                                            this.status = ui_text(
                                                                                &this.settings.ui_language,
                                                                                "Copied headers",
                                                                            );
                                                                            cx.notify();
                                                                        });
                                                                    }),
                                                                )
                                                            }
                                                        },
                                                    )
                                            }),
                                    ),
                            )
                            .child(if is_sse && response_view != ResponseBodyView::Raw {
                                let event_cards = sse_events
                                    .iter()
                                    .map(|ev| {
                                        let formatted_data = serde_json::from_str::<serde_json::Value>(&ev.data)
                                            .ok()
                                            .and_then(|v| serde_json::to_string_pretty(&v).ok())
                                            .unwrap_or_else(|| ev.data.clone());
                                        let badge_color = if ev.event_type.eq_ignore_ascii_case("error") {
                                            cx.theme().red
                                        } else if ev.event_type == "message" {
                                            cx.theme().blue
                                        } else {
                                            cx.theme().green
                                        };
                                        v_flex()
                                            .w_full()
                                            .gap_1()
                                            .p_2()
                                            .rounded_md()
                                            .border_1()
                                            .border_color(border)
                                            .bg(muted_bg.opacity(0.45))
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_2()
                                                    .child(
                                                        h_flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_family(mono_font.clone())
                                                                    .font_features(tabular_numbers())
                                                                    .text_color(muted_foreground)
                                                                    .child(format!("#{}", ev.index)),
                                                            )
                                                            .child(
                                                                div()
                                                                    .px_1p5()
                                                                    .py_0p5()
                                                                    .rounded_sm()
                                                                    .bg(badge_color.opacity(0.14))
                                                                    .text_xs()
                                                                    .font_family(mono_font.clone())
                                                                    .font_weight(FontWeight::SEMIBOLD)
                                                                    .text_color(badge_color)
                                                                    .child(ev.event_type.clone()),
                                                            )
                                                            .when_some(ev.id.as_ref(), |row, id| {
                                                                row.child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_family(mono_font.clone())
                                                                        .text_color(muted_foreground)
                                                                        .child(format!("id: {id}")),
                                                                )
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_family(mono_font.clone())
                                                            .font_features(tabular_numbers())
                                                            .text_color(muted_foreground)
                                                            .child(format!("+{} ms", ev.elapsed_ms)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .text_xs()
                                                    .font_family(mono_font.clone())
                                                    .whitespace_normal()
                                                    .child(formatted_data),
                                            )
                                    })
                                    .collect::<Vec<_>>();
                                div()
                                    .id(format!("sse-events-scroll-{tab_id}"))
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .px_3()
                                    .pb_3()
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .gap_2()
                                            .when(event_cards.is_empty() && sse_streaming, |col| {
                                                col.child(
                                                    h_flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .p_3()
                                                        .rounded_md()
                                                        .border_1()
                                                        .border_color(cx.theme().blue.opacity(0.4))
                                                        .child(
                                                            Icon::new(assets::IconName::LoaderCircle)
                                                                .small()
                                                                .text_color(cx.theme().blue),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_sm()
                                                                .text_color(muted_foreground)
                                                                .child(ui_text(
                                                                    &ui_language,
                                                                    "Connected to event stream — waiting for events…",
                                                                )),
                                                        ),
                                                )
                                            })
                                            .children(event_cards)
                                            .when(sse_truncated, |col| {
                                                col.child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(cx.theme().yellow)
                                                        .child(ui_text(
                                                            &ui_language,
                                                            "Stream reached display limit and was truncated.",
                                                        )),
                                                )
                                            }),
                                    )
                                    .into_any_element()
                            } else if response_view == ResponseBodyView::Tree {
                                self.render_json_response_tree(tab_id, &body_text, cx)
                            } else {
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .child(super::super::editor_pane::ThemedEditor::new(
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
                                    ))
                                    .into_any_element()
                            });
                        content.into_any_element()
                    }
                    RequestResponseSection::Headers => {
                        if header_pairs.is_empty() {
                            pane_hint_row(
                                assets::IconName::Inbox,
                                ui_text(&ui_language, "No response headers."),
                                cx.theme(),
                            )
                        } else {
                            let filter_query = self
                                .response_headers_filter
                                .read(cx)
                                .value()
                                .trim()
                                .to_lowercase();
                            let filtered: Vec<(String, String)> = header_pairs
                                .iter()
                                .filter(|(name, value)| {
                                    filter_query.is_empty()
                                        || name.to_lowercase().contains(&filter_query)
                                        || value.to_lowercase().contains(&filter_query)
                                })
                                .cloned()
                                .collect();
                            v_flex()
                                .w_full()
                                .gap_2()
                                .child(
                                    Input::new(&self.response_headers_filter)
                                        .small()
                                        .aria_label(ui_text(&ui_language, "Filter headers"))
                                        .w_full(),
                                )
                                .children(filtered.into_iter().enumerate().map(|(h_idx, (name, value))| {
                                    let copy_val = format!("{name}: {value}");
                                    h_flex()
                                        .w_full()
                                        .items_start()
                                        .gap_2()
                                        .px_2()
                                        .when(self.settings.compact_rows, |this| this.py_1())
                                        .when(!self.settings.compact_rows, |this| this.py_1p5())
                                        .rounded(cx.theme().radius)
                                        .border_b_1()
                                        .border_color(border)
                                        .hover(|this| this.bg(cx.theme().list_hover))
                                        .child(
                                            div()
                                                .flex_none()
                                                .w(px(160.))
                                                .truncate()
                                                .font_family(mono_font.clone())
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(muted_foreground)
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .font_family(mono_font.clone())
                                                .text_xs()
                                                .text_color(cx.theme().foreground)
                                                .child(value),
                                        )
                                        .child(
                                            Clipboard::new(format!(
                                                "copy-resp-header-{tab_id}-{h_idx}"
                                            ))
                                            .value(copy_val),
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
                                .child(ui_text(
                                    &ui_language,
                                    "Contract validation was skipped (response truncated or unavailable).",
                                ))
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
                                                .child(ui_text(
                                                    &ui_language,
                                                    "Response matches OpenAPI contract",
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_foreground)
                                        .child(ui_text_with(
                                            &ui_language,
                                            "Matched status {status} · media type {media}",
                                            &[
                                                (
                                                    "{status}",
                                                    report
                                                        .matched_status
                                                        .as_deref()
                                                        .unwrap_or("documented"),
                                                ),
                                                (
                                                    "{media}",
                                                    report
                                                        .matched_content_type
                                                        .as_deref()
                                                        .unwrap_or("any"),
                                                ),
                                            ],
                                        )),
                                )
                                .into_any_element(),
                            Some(report) => v_flex()
                                .w_full()
                                .gap_2()
                                .child(
                                    Alert::warning(
                                        format!("contract-issues-summary-{tab_id}"),
                                        ui_text_with(
                                            &ui_language,
                                            "Found {count} OpenAPI contract mismatch(es) against this operation's response schema.",
                                            &[("{count}", &report.issues.len().to_string())],
                                        ),
                                    )
                                    // Keep the variant tint and border, but
                                    // paint the copy with the accent text color.
                                    .text_color(cx.theme().yellow)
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
                        let started_detail = if pending {
                            ui_text(&ui_language, "Waiting for the server response…")
                        } else {
                            ui_text(&ui_language, "Request dispatched to server")
                        };
                        let entries = vec![
                            (
                                ui_text(&ui_language, "Started"),
                                started_detail,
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

            
            let show_response_editor = !pending
                && !failed
                && !result_text.is_empty()
                && response_section == RequestResponseSection::Response
                && !(response_view == ResponseBodyView::Tree && !is_sse);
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


        right_panel.into_any_element()
    }
}
