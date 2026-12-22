//! Shared workspace view builders.

use super::*;

pub(crate) fn hex_color(value: &str) -> Option<Hsla> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 && hex.len() != 8 {
        return None;
    }
    let r = u32::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u32::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u32::from_str_radix(&hex[4..6], 16).ok()?;
    let mut color: Hsla = rgb((r << 16) | (g << 8) | b).into();
    if hex.len() == 8 {
        let a = u32::from_str_radix(&hex[6..8], 16).ok()?;
        color.a = a as f32 / 255.0;
    }
    Some(color)
}

/// Miniature mock-window preview of a theme preset: tab bar, sidebar,
/// syntax-colored editor lines, and status bar, all sampled from the
/// preset's own config. Clicking applies the preset.
pub(crate) fn theme_preview_card(
    preset: ThemePreset,
    selected: bool,
    fallback: &Theme,
    ui_language: &str,
    workspace: Entity<Workspace>,
) -> AnyElement {
    let config = preset.config();
    let colors = &config.colors;
    let pick =
        |hex: &Option<SharedString>, fb: Hsla| hex.as_deref().and_then(hex_color).unwrap_or(fb);
    let background = pick(&colors.background, fallback.background);
    let tab_bar = pick(&colors.tab_bar, fallback.tab_bar);
    let sidebar = pick(&colors.sidebar, fallback.muted);
    let muted = pick(&colors.muted, fallback.muted);
    let border = pick(&colors.border, fallback.border);
    let accent = pick(&colors.accent, fallback.blue);
    let accent_fg = pick(&colors.accent_foreground, fallback.background);
    let highlight = config.highlight.as_ref();
    let editor_bg = highlight
        .and_then(|hl| hl.editor_background)
        .unwrap_or(background);
    let syntax_color = |color: Option<Hsla>| color.unwrap_or(fallback.muted_foreground);
    let (keyword, string, number, function, ty, property, comment) = match highlight {
        Some(hl) => {
            let pick_syntax = |style: Option<gpui_kit::component::highlighter::ThemeStyle>| {
                style.map(HighlightStyle::from).and_then(|s| s.color)
            };
            (
                syntax_color(pick_syntax(hl.syntax.keyword)),
                syntax_color(pick_syntax(hl.syntax.string)),
                syntax_color(pick_syntax(hl.syntax.number)),
                syntax_color(pick_syntax(hl.syntax.function)),
                syntax_color(pick_syntax(hl.syntax.type_)),
                syntax_color(pick_syntax(hl.syntax.property)),
                syntax_color(pick_syntax(hl.syntax.comment)),
            )
        }
        None => (
            fallback.muted_foreground,
            fallback.muted_foreground,
            fallback.muted_foreground,
            fallback.muted_foreground,
            fallback.muted_foreground,
            fallback.muted_foreground,
            fallback.muted_foreground,
        ),
    };
    let selected_border = fallback.blue;
    let key_workspace = workspace.clone();
    let segment = |width: f32, color: Hsla| {
        div()
            .flex_none()
            .w(px(width))
            .h(px(4.))
            .rounded_full()
            .bg(color)
    };
    let code_line = |segments: Vec<Div>| {
        let mut row = h_flex().w_full().items_center().gap_1();
        for segment in segments {
            row = row.child(segment);
        }
        row
    };
    let sidebar_bar = |width_frac: f32, color: Hsla| {
        div()
            .w(px(20. * width_frac))
            .h(px(4.))
            .rounded_full()
            .bg(color)
    };

    v_flex()
        .w(px(124.))
        .gap_1()
        .child(
            div()
                .id(format!("theme-preview-{}", preset.id()))
                .w_full()
                .h(px(80.))
                .rounded(fallback.radius_lg)
                .border_1()
                .border_color(border)
                .when(selected, |this| {
                    this.border_2().border_color(selected_border).shadow_sm()
                })
                .overflow_hidden()
                .cursor_pointer()
                .aria_label(ui_text(ui_language, "Theme: {name}").replace("{name}", preset.label()))
                .hover(|this| this.border_color(selected_border).shadow_sm())
                .focusable()
                .tab_stop(true)
                .focus_visible(move |style| {
                    style
                        .rounded(fallback.radius_lg)
                        .border_2()
                        .border_color(selected_border)
                })
                .on_key_down(move |event: &KeyDownEvent, _, app| {
                    if is_activation_key(event) {
                        key_workspace.update(app, |this, cx| {
                            this.set_theme_preset(preset, cx);
                            cx.notify();
                        });
                    }
                })
                .on_click(move |_, _, app| {
                    workspace.update(app, |this, cx| {
                        this.set_theme_preset(preset, cx);
                        cx.notify();
                    });
                })
                .child(
                    v_flex()
                        .size_full()
                        .child(
                            h_flex()
                                .w_full()
                                .h(px(13.))
                                .flex_none()
                                .items_center()
                                .gap_1()
                                .px_1()
                                .bg(tab_bar)
                                .border_b_1()
                                .border_color(border)
                                .child(div().w(px(5.)).h(px(5.)).rounded_full().bg(accent))
                                .child(div().w(px(5.)).h(px(5.)).rounded_full().bg(muted))
                                .child(
                                    div()
                                        .w(px(5.))
                                        .h(px(5.))
                                        .rounded_full()
                                        .bg(accent_fg.opacity(0.5)),
                                )
                                .child(
                                    div()
                                        .ml_1()
                                        .w(px(18.))
                                        .h(px(5.))
                                        .rounded_full()
                                        .bg(accent.opacity(0.85)),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_1()
                                .min_h_0()
                                .child(
                                    v_flex()
                                        .w(px(26.))
                                        .flex_none()
                                        .h_full()
                                        .gap_1()
                                        .p_1()
                                        .bg(sidebar)
                                        .border_r_1()
                                        .border_color(border)
                                        .child(sidebar_bar(1.0, accent.opacity(0.8)))
                                        .child(sidebar_bar(0.7, muted))
                                        .child(sidebar_bar(0.85, muted))
                                        .child(sidebar_bar(0.55, muted)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .bg(editor_bg)
                                        .p_1p5()
                                        .child(
                                            v_flex()
                                                .w_full()
                                                .gap_1()
                                                .child(code_line(vec![
                                                    segment(12., keyword),
                                                    segment(18., property),
                                                    segment(24., string),
                                                ]))
                                                .child(code_line(vec![
                                                    segment(16., function),
                                                    segment(10., number),
                                                    segment(14., ty),
                                                ]))
                                                .child(code_line(vec![
                                                    segment(20., property),
                                                    segment(12., keyword),
                                                ]))
                                                .child(code_line(vec![segment(
                                                    28.,
                                                    comment.opacity(0.55),
                                                )]))
                                                .child(code_line(vec![
                                                    segment(10., ty),
                                                    segment(22., string),
                                                ])),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .h(px(9.))
                                .flex_none()
                                .items_center()
                                .gap_1()
                                .px_1()
                                .bg(accent)
                                .child(
                                    div()
                                        .w(px(12.))
                                        .h(px(3.))
                                        .rounded_full()
                                        .bg(accent_fg.opacity(0.7)),
                                )
                                .child(
                                    div()
                                        .w(px(8.))
                                        .h(px(3.))
                                        .rounded_full()
                                        .bg(accent_fg.opacity(0.45)),
                                ),
                        ),
                ),
        )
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
                        .text_sm()
                        .when(selected, |this| this.font_weight(FontWeight::SEMIBOLD))
                        .child(preset.label()),
                )
                .when(selected, |this| {
                    this.child(
                        Icon::new(assets::IconName::Check)
                            .flex_none()
                            .small()
                            .text_color(fallback.blue),
                    )
                }),
        )
        .into_any_element()
}

impl Workspace {
    pub(crate) fn request_param_row_element(
        &self,
        tab_id: u64,
        row: &RequestParamRowView,
        workspace: Entity<Workspace>,
        theme: &Theme,
    ) -> AnyElement {
        let row_index = row.index;
        let checkbox_workspace = workspace.clone();
        let name_cell: AnyElement = if row.custom {
            match &row.name_input {
                Some(input) => Input::new(input)
                    .disabled(!row.enabled)
                    .aria_label(ui_text(&self.settings.ui_language, "Parameter name"))
                    .w_full()
                    .into_any_element(),
                None => div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(ui_text(&self.settings.ui_language, "Name"))
                    .into_any_element(),
            }
        } else {
            h_flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .font_family(theme.mono_font_family.clone())
                        .text_sm()
                        .truncate()
                        .text_color(if row.enabled {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        })
                        .child(row.name.clone()),
                )
                .when(row.required, |this| {
                    this.child(required_badge(theme, &self.settings.ui_language))
                })
                .into_any_element()
        };
        let include_label = format!(
            "{} {} {}",
            ui_text(&self.settings.ui_language, "Include"),
            row.location,
            row.name
        );
        h_flex()
            .w_full()
            .items_center()
            .gap_2()
            .when(self.settings.compact_rows, |this| this.py_0p5())
            .when(!self.settings.compact_rows, |this| this.py_1())
            .border_b_1()
            .border_color(theme.border)
            .hover(|this| this.bg(theme.list_hover))
            .child(
                div().flex_none().w(px(28.)).child(
                    Checkbox::new(format!("request-param-enabled-{tab_id}-{row_index}"))
                        .small()
                        .checked(row.enabled)
                        .accessibility_label(include_label.clone())
                        .tooltip(include_label)
                        .on_click(move |checked, _, cx| {
                            checkbox_workspace.update(cx, |this, cx| {
                                this.set_request_param_enabled(tab_id, row_index, *checked, cx);
                            });
                        }),
                ),
            )
            .child(div().flex_1().min_w_0().child(name_cell))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&row.value_input)
                                .disabled(!row.enabled)
                                .aria_label(format!(
                                    "{} {}",
                                    row.name,
                                    ui_text(&self.settings.ui_language, "value")
                                ))
                                .w_full(),
                        ),
                    )
                    .when(!row.enum_values.is_empty(), |this| {
                        let enum_options = row.enum_values.clone();
                        let value_input = row.value_input.clone();
                        let current_value = row.value.clone();
                        let pick_label = ui_text(&self.settings.ui_language, "Choose value");
                        this.child(
                            Button::new(format!("request-param-enum-{tab_id}-{row_index}"))
                                .outline()
                                .small()
                                .disabled(!row.enabled)
                                .dropdown_caret(true)
                                .tooltip(pick_label.clone())
                                .accessibility_label(pick_label)
                                .dropdown_menu_with_anchor(
                                    Anchor::BottomRight,
                                    move |menu, _, _| {
                                        enum_options.iter().fold(menu, |menu, option| {
                                            let opt_val = option.clone();
                                            let input = value_input.clone();
                                            menu.item(
                                                PopupMenuItem::new(option.clone())
                                                    .checked(current_value == *option)
                                                    .on_click(move |_, window, app| {
                                                        input.update(app, |state, cx| {
                                                            state.set_value(
                                                                opt_val.clone(),
                                                                window,
                                                                cx,
                                                            );
                                                        });
                                                    }),
                                            )
                                        })
                                    },
                                ),
                        )
                    }),
            )
            .child({
                let desc_tooltip = row.description.clone();
                div()
                    .id(format!("request-param-desc-{tab_id}-{row_index}"))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .when(!desc_tooltip.is_empty(), |this| {
                        this.tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(desc_tooltip.clone())
                                .build(window, cx)
                        })
                    })
                    .child(row.description.clone())
            })
            .when_some(row.list_item.clone(), |this, _| {
                let up_workspace = workspace.clone();
                let down_workspace = workspace.clone();
                this.child(
                    h_flex()
                        .flex_none()
                        .items_center()
                        .child(
                            Button::new(format!("request-param-up-{tab_id}-{row_index}"))
                                .icon(assets::IconName::ChevronUp)
                                .ghost()
                                .small()
                                .accessibility_label(ui_text(
                                    &self.settings.ui_language,
                                    "Move item up",
                                ))
                                .tooltip(ui_text(&self.settings.ui_language, "Move item up"))
                                .on_click(move |_, _, cx| {
                                    up_workspace.update(cx, |this, cx| {
                                        this.move_request_param_item(tab_id, row_index, -1, cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new(format!("request-param-down-{tab_id}-{row_index}"))
                                .icon(assets::IconName::ChevronDown)
                                .ghost()
                                .small()
                                .accessibility_label(ui_text(
                                    &self.settings.ui_language,
                                    "Move item down",
                                ))
                                .tooltip(ui_text(&self.settings.ui_language, "Move item down"))
                                .on_click(move |_, _, cx| {
                                    down_workspace.update(cx, |this, cx| {
                                        this.move_request_param_item(tab_id, row_index, 1, cx);
                                    });
                                }),
                        ),
                )
            })
            .child(
                div().flex_none().child(
                    Button::new(format!("request-param-remove-{tab_id}-{row_index}"))
                        .icon(assets::IconName::Trash)
                        .ghost()
                        .small()
                        .accessibility_label(ui_text(
                            &self.settings.ui_language,
                            "Remove parameter",
                        ))
                        .tooltip(ui_text(&self.settings.ui_language, "Remove parameter"))
                        .on_click(move |_, _, cx| {
                            workspace.update(cx, |this, cx| {
                                this.remove_request_param(tab_id, row_index, cx);
                            });
                        }),
                ),
            )
            .into_any_element()
    }

    pub(crate) fn render_response_panel(
        &mut self,
        result_text: &str,
        request_pending: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let parsed = parse_response(result_text);
        let theme = cx.theme();
        let border = theme.border;
        let muted = theme.muted;
        let muted_foreground = theme.muted_foreground;
        let response_status_color = parsed.status_code().map(|code| status_color(code, theme));
        let body_is_long = parsed.summary.is_some()
            && parsed.body.chars().count() > RESPONSE_BODY_PREVIEW_CHAR_LIMIT;
        let displayed_body = response_body_preview(&parsed.body, self.response_body_expanded);
        let response_heading = if request_pending {
            "Request in progress"
        } else if result_text.starts_with("Request canceled") {
            "Request canceled"
        } else if result_text.starts_with("Request failed:") {
            "Request failed"
        } else {
            "Response"
        };
        let response_header = h_flex()
            .w_full()
            .items_center()
            .flex_wrap()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(ui_text(&self.settings.ui_language, response_heading)),
            )
            .child(response_status_chips(
                &parsed,
                theme,
                theme.background,
                false,
            ))
            .child(response_copy_buttons(
                "copy-response",
                result_text,
                if parsed.summary.is_some() {
                    Some("copy-response-body")
                } else {
                    None
                },
                &parsed.body,
                &self.settings.ui_language,
            ));
        let mut section = v_flex()
            .gap_3()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(
                response_status_color
                    .map(|color| color.opacity(0.45))
                    .unwrap_or(border),
            )
            .bg(muted)
            .p_4()
            .child(response_header);
        if parsed.summary.is_some() {
            if !parsed.headers.is_empty() {
                section = section
                    .child(micro_label(
                        ui_text(&self.settings.ui_language, "Response headers"),
                        muted_foreground,
                    ))
                    .child(response_code_block(parsed.headers.clone(), theme));
            }
            section = section
                .child(micro_label(
                    ui_text(&self.settings.ui_language, "Response body"),
                    muted_foreground,
                ))
                .child(response_code_block(displayed_body, theme));
            if body_is_long {
                section = section.child(
                    Button::new("toggle-response-body")
                        .label(ui_text(
                            &self.settings.ui_language,
                            if self.response_body_expanded {
                                "Collapse response body"
                            } else {
                                "Show full response body"
                            },
                        ))
                        .ghost()
                        .accessibility_label(ui_text(
                            &self.settings.ui_language,
                            if self.response_body_expanded {
                                "Collapse response body"
                            } else {
                                "Show full response body"
                            },
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.response_body_expanded = !this.response_body_expanded;
                            cx.notify();
                        })),
                );
            }
        } else {
            section = section.child(response_code_block(parsed.body.clone(), theme));
        }
        section.into_any_element()
    }
}

// A single-use view builder; each argument is a distinct piece of render context.
#[allow(clippy::too_many_arguments)]
pub(crate) fn response_block(
    response: &api::Response,
    schemas: &[(String, serde_json::Value)],
    document_id: u64,
    operation_index: usize,
    selected_media_type: Option<&str>,
    workspace: Entity<Workspace>,
    ui_language: &str,
    theme: &Theme,
) -> AnyElement {
    let status_color = status_color(&response.status, theme);
    let mut block = v_flex()
        .gap_1()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .child(
            h_flex()
                .items_center()
                .gap_3()
                .child(status_chip(response.status.clone(), status_color))
                .child(div().flex_1().text_sm().child(response.description.clone())),
        );
    for (name, description) in &response.headers {
        block = block.child(
            h_flex()
                .w_full()
                .items_baseline()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .font_family(theme.mono_font_family.clone())
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(description.clone()),
                ),
        );
    }
    let selected_content = selected_media_type
        .and_then(|selected| {
            response
                .content
                .iter()
                .find(|(media_type, _)| media_type == selected)
        })
        .or_else(|| response.content.first());
    if let Some((media_type, media)) = selected_content {
        let current_content_type = media_type.clone();
        let response_status = response.status.clone();
        let media_types = response
            .content
            .iter()
            .map(|(media_type, _)| media_type.clone())
            .collect::<Vec<_>>();
        let content_type_selector = Button::new(format!(
            "response-content-type-{document_id}-{operation_index}-{}",
            response.status
        ))
        .label(current_content_type.clone())
        .outline()
        .dropdown_caret(true)
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            media_types.iter().fold(menu, |menu, media_type| {
                let workspace = workspace.clone();
                let selected_type = media_type.clone();
                let response_status = response_status.clone();
                menu.item(
                    PopupMenuItem::new(media_type.clone())
                        .checked(media_type == &current_content_type)
                        .on_click(move |_, _, app| {
                            workspace.update(app, |this, cx| {
                                this.selected_response_content_types.insert(
                                    (document_id, operation_index, response_status.clone()),
                                    selected_type.clone(),
                                );
                                cx.notify();
                            });
                        }),
                )
            })
        });
        block = block.child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .child(micro_label(
                    ui_text(ui_language, "Response body"),
                    theme.muted_foreground,
                ))
                .child(content_type_selector),
        );
        let schema = media.get("schema");
        if let Some(examples) = media
            .get("examples")
            .and_then(serde_json::Value::as_object)
            .filter(|examples| !examples.is_empty())
        {
            for (name, example) in examples {
                if let Some(value) = example.get("value") {
                    block = block.child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(format!("{} · {name}", ui_text(ui_language, "Example"))),
                    );
                    block = block.child(example_code_block(
                        api::format_example_for_media_type(media_type, value, schema),
                        media_type,
                        theme,
                        format!(
                            "copy-response-example-{document_id}-{operation_index}-{}-{name}",
                            response.status
                        ),
                        ui_language,
                    ));
                }
            }
        } else if let Some(example) = api::media_type_example(media, schemas) {
            block = block.child(micro_label(
                ui_text(ui_language, "Example"),
                theme.muted_foreground,
            ));
            block = block.child(example_code_block(
                api::format_example_for_media_type(media_type, &example, schema),
                media_type,
                theme,
                format!(
                    "copy-response-example-{document_id}-{operation_index}-{}",
                    response.status
                ),
                ui_language,
            ));
        }
    }
    block.into_any_element()
}

mod document_tools;
mod editor_pane;
mod overlays;
mod preview;
mod problems;
pub(crate) mod request_tab;
mod settings_tab;
mod status_bar;
mod title_bar;
mod welcome;

pub(crate) use document_tools::{
    ToolbarTier, clickable_row, diagnostics_badge, format_menu, pane_tab, selectable_chip,
    toolbar_button, toolbar_divider, toolbar_tier, validation_indicator,
};
#[cfg(test)]
pub(crate) use request_tab::build_curl_command;
