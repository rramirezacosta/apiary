//! Problems panel listing validation diagnostics.

use super::*;

impl Workspace {
    pub(crate) fn render_problems_panel(
        &mut self,
        spec_diagnostics: &[spec::Diagnostic],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mono_font = cx.theme().mono_font_family.clone();
        let muted_foreground = cx.theme().muted_foreground;
        let tab_border = cx.theme().border;
        let ui_language = self.settings.ui_language.clone();
        let problems_workspace = cx.entity();
        let diagnostics_count = spec_diagnostics.len();
        let error_count = spec_diagnostics
            .iter()
            .filter(|d| d.severity == spec::Severity::Error)
            .count();
        let warning_count = spec_diagnostics
            .iter()
            .filter(|d| d.severity == spec::Severity::Warning)
            .count();
        let info_count = spec_diagnostics
            .iter()
            .filter(|d| d.severity == spec::Severity::Info)
            .count();
        let filter_query = self.problems_filter.read(cx).value().trim().to_lowercase();
        let severity_filter = self.problems_severity_filter;
        let filtered_diagnostics: Vec<&spec::Diagnostic> = spec_diagnostics
            .iter()
            .filter(|diagnostic| {
                severity_filter.is_none_or(|sev| diagnostic.severity == sev)
                    && (filter_query.is_empty()
                        || diagnostic.message.to_lowercase().contains(&filter_query)
                        || diagnostic
                            .pointer
                            .as_deref()
                            .is_some_and(|pointer| pointer.to_lowercase().contains(&filter_query)))
            })
            .collect();
        let problem_color = if diagnostics_count == 0 {
            cx.theme().green
        } else if error_count > 0 {
            cx.theme().red
        } else if warning_count > 0 {
            cx.theme().yellow
        } else {
            cx.theme().blue
        };
        let problems_hover_bg = cx.theme().blue.opacity(0.28);
        let grip_color = cx.theme().muted_foreground.opacity(0.45);
        let diagnostics_panel = v_flex()
            .w_full()
            .h(px(self.settings.problems_panel_height))
            .border_t_1()
            .border_color(tab_border)
            .bg(cx.theme().muted)
            .child(
                h_flex()
                    .id("problems-resize-handle")
                    .flex_none()
                    .w_full()
                    .h(px(7.))
                    .items_center()
                    .justify_center()
                    .cursor_ns_resize()
                    .aria_label(ui_text(&self.settings.ui_language, "Resize Problems panel"))
                    .hover(move |this| this.bg(problems_hover_bg))
                    .child(div().w(px(36.)).h(px(2.)).rounded_full().bg(grip_color))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            if event.click_count >= 2 {
                                this.problems_drag_origin = None;
                                this.settings.problems_panel_height =
                                    AppSettings::default().problems_panel_height;
                                save_settings(&this.settings);
                                cx.notify();
                                return;
                            }
                            this.problems_drag_origin =
                                Some((event.position, this.settings.problems_panel_height));
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        if let Some((origin, start_height)) = this.problems_drag_origin {
                            let height = (start_height + (origin.y - event.position.y).as_f32())
                                .clamp(110., 480.);
                            if (height - this.settings.problems_panel_height).abs() >= 1. {
                                this.settings.problems_panel_height = height;
                                cx.notify();
                            }
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.problems_drag_origin.take().is_some() {
                                save_settings(&this.settings);
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if this.problems_drag_origin.take().is_some() {
                                save_settings(&this.settings);
                                cx.notify();
                            }
                        }),
                    ),
            )
            .child(
                div().w_full().px_2().pt_1().child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(section_label_owned(
                                    ui_text(&self.settings.ui_language, "Problems"),
                                    cx.theme().foreground,
                                ))
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(if diagnostics_count == 0 {
                                            cx.theme().background
                                        } else {
                                            problem_color.opacity(opacity::BADGE_FILL)
                                        })
                                        .text_color(if diagnostics_count == 0 {
                                            cx.theme().foreground
                                        } else {
                                            problem_color
                                        })
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .child(if diagnostics_count == 0 {
                                            ui_text(&self.settings.ui_language, "All clear")
                                        } else {
                                            let mut parts = Vec::new();
                                            if error_count > 0 {
                                                parts.push(format!(
                                                    "{error_count} {}",
                                                    ui_text(
                                                        &self.settings.ui_language,
                                                        if error_count == 1 {
                                                            "error"
                                                        } else {
                                                            "errors"
                                                        }
                                                    )
                                                ));
                                            }
                                            if warning_count > 0 {
                                                parts.push(format!(
                                                    "{warning_count} {}",
                                                    if warning_count == 1 {
                                                        "warning"
                                                    } else {
                                                        "warnings"
                                                    }
                                                ));
                                            }
                                            if info_count > 0 {
                                                parts.push(format!("{info_count} info"));
                                            }
                                            parts.join(" · ")
                                        }),
                                ),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .when(diagnostics_count > 0, |this| {
                                    this.child(
                                        Button::new("problems-filter-all")
                                            .label(ui_text(&ui_language, "All"))
                                            .ghost()
                                            .xsmall()
                                            .selected(severity_filter.is_none())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.problems_severity_filter = None;
                                                cx.notify();
                                            })),
                                    )
                                    .when(error_count > 0, |this| {
                                        this.child(
                                            Button::new("problems-filter-errors")
                                                .label(format!(
                                                    "{} ({error_count})",
                                                    ui_text(&ui_language, "Errors")
                                                ))
                                                .ghost()
                                                .xsmall()
                                                .selected(
                                                    severity_filter == Some(spec::Severity::Error),
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.problems_severity_filter =
                                                        Some(spec::Severity::Error);
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .when(warning_count > 0, |this| {
                                        this.child(
                                            Button::new("problems-filter-warnings")
                                                .label(format!(
                                                    "{} ({warning_count})",
                                                    ui_text(&ui_language, "Warnings")
                                                ))
                                                .ghost()
                                                .xsmall()
                                                .selected(
                                                    severity_filter
                                                        == Some(spec::Severity::Warning),
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.problems_severity_filter =
                                                        Some(spec::Severity::Warning);
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .child(
                                        div().w(px(200.)).child(
                                            Input::new(&self.problems_filter).small().aria_label(
                                                ui_text(&ui_language, "Filter problems"),
                                            ),
                                        ),
                                    )
                                })
                                .child(
                                    Button::new("close-problems")
                                        .icon(assets::IconName::X)
                                        .ghost()
                                        .small()
                                        .tooltip(ui_text(&self.settings.ui_language, "Close"))
                                        .accessibility_label(ui_text(
                                            &self.settings.ui_language,
                                            "Close",
                                        ))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.diagnostics_open = false;
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px_2()
                    .pb_2()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1()
                            .when(spec_diagnostics.is_empty(), |this| {
                                this.child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .gap_2()
                                        .px_1()
                                        .child(
                                            Icon::new(assets::IconName::Check)
                                                .flex_none()
                                                .small()
                                                .text_color(cx.theme().green),
                                        )
                                        .child(div().text_sm().text_color(muted_foreground).child(
                                            ui_text(
                                                &self.settings.ui_language,
                                                "No validation problems.",
                                            ),
                                        )),
                                )
                            })
                            .when(
                                !spec_diagnostics.is_empty() && filtered_diagnostics.is_empty(),
                                |this| {
                                    this.child(
                                        div().px_1().text_sm().text_color(muted_foreground).child(
                                            ui_text(
                                                &self.settings.ui_language,
                                                "No problems match this filter.",
                                            ),
                                        ),
                                    )
                                },
                            )
                            .children(filtered_diagnostics.into_iter().take(100).enumerate().map(
                                |(index, diagnostic)| {
                                    let line = diagnostic.range.start_line;
                                    let column = diagnostic.range.start_column;
                                    let (severity_icon, severity_color, severity_label) =
                                        match diagnostic.severity {
                                            spec::Severity::Error => (
                                                assets::IconName::CircleAlert,
                                                cx.theme().red,
                                                "ERROR",
                                            ),
                                            spec::Severity::Warning => (
                                                assets::IconName::TriangleAlert,
                                                cx.theme().yellow,
                                                "WARNING",
                                            ),
                                            spec::Severity::Info => {
                                                (assets::IconName::Info, cx.theme().blue, "INFO")
                                            }
                                        };
                                    let problem_workspace = problems_workspace.clone();
                                    let message = diagnostic.message.clone();
                                    clickable_row(
                                        format!("problem-{index}-{line}-{column}"),
                                        format!(
                                            "{severity_label} · Ln {}, Col {}: {message}",
                                            line + 1,
                                            column + 1
                                        ),
                                        cx.theme(),
                                        Some(cx.theme().list_hover),
                                        move |window, cx| {
                                            let _ = problem_workspace.update(cx, |this, cx| {
                                                if let Some(editor) = this
                                                    .active()
                                                    .map(|document| document.editor.clone())
                                                {
                                                    editor.update(cx, |state, cx| {
                                                        state.set_cursor_position(
                                                            Position::new(
                                                                line.try_into().unwrap_or(u32::MAX),
                                                                column
                                                                    .try_into()
                                                                    .unwrap_or(u32::MAX),
                                                            ),
                                                            window,
                                                            cx,
                                                        );
                                                        state.focus(window, cx);
                                                    });
                                                }
                                                this.status = format!(
                                                    "{} {}",
                                                    ui_text(
                                                        &this.settings.ui_language,
                                                        "Focused validation problem at line"
                                                    ),
                                                    line + 1
                                                );
                                                cx.notify();
                                            });
                                        },
                                    )
                                    .role(Role::ListItem)
                                    .w_full()
                                    .gap_2()
                                    .px_1()
                                    .py_0p5()
                                    .rounded(cx.theme().radius)
                                    .child(
                                        Icon::new(severity_icon)
                                            .flex_none()
                                            .small()
                                            .text_color(severity_color),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .child(message),
                                    )
                                    .when_some(
                                        diagnostic.pointer.as_ref().filter(|p| !p.is_empty()),
                                        |this, pointer| {
                                            this.child(
                                                div()
                                                    .flex_none()
                                                    .max_w(px(220.))
                                                    .truncate()
                                                    .font_family(mono_font.clone())
                                                    .text_xs()
                                                    .text_color(muted_foreground)
                                                    .child(pointer.clone()),
                                            )
                                        },
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_family(mono_font.clone())
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(format!("Ln {}, Col {}", line + 1, column + 1)),
                                    )
                                },
                            )),
                    ),
            );
        diagnostics_panel.into_any_element()
    }
}
