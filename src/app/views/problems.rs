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
        let problem_color = if diagnostics_count == 0 {
            cx.theme().green
        } else {
            cx.theme().red
        };
        let problems_hover_bg = cx.theme().list_hover;
        let diagnostics_panel = v_flex()
            .w_full()
            .h(px(self.settings.problems_panel_height))
            .border_t_1()
            .border_color(tab_border)
            .bg(cx.theme().muted)
            .child(
                div()
                    .id("problems-resize-handle")
                    .flex_none()
                    .w_full()
                    .h(px(7.))
                    .cursor_ns_resize()
                    .aria_label(ui_text(&self.settings.ui_language, "Resize Problems panel"))
                    .hover(move |this| this.bg(problems_hover_bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, _| {
                            this.problems_drag_origin =
                                Some((event.position, this.settings.problems_panel_height));
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        if let Some((origin, start_height)) = this.problems_drag_origin {
                            let height =
                                (start_height + (origin.y - event.position.y).as_f32())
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
                div()
                    .w_full()
                    .px_2()
                    .pt_1()
                    .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(section_label_owned(ui_text(&self.settings.ui_language, "Problems"), cx.theme().foreground))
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
                                format!(
                                    "{diagnostics_count} {}",
                                    ui_text(
                                        &self.settings.ui_language,
                                        if diagnostics_count == 1 { "issue" } else { "issues" }
                                    )
                                )
                            }),
                    )
                    .child(
                        Button::new("close-problems")
                            .icon(assets::IconName::X)
                            .ghost()
                            .small()
                            .tooltip(ui_text(&self.settings.ui_language, "Close"))
                            .accessibility_label(ui_text(&self.settings.ui_language, "Close"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.diagnostics_open = false;
                                cx.notify();
                            })),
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
                    .child(v_flex().w_full().gap_1()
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
                        .child(
                            div()
                                .text_sm()
                                .text_color(muted_foreground)
                                .child(ui_text(&self.settings.ui_language, "No validation problems.")),
                        ),
                )
            })
            .children(spec_diagnostics.iter().take(100).enumerate().map(|(index, diagnostic)| {
                let line = diagnostic.range.start_line;
                let column = diagnostic.range.start_column;
                let (severity_icon, severity_color) = match diagnostic.severity {
                    spec::Severity::Error => (assets::IconName::CircleAlert, cx.theme().red),
                };
                let problem_workspace = problems_workspace.clone();
                let problem_language = ui_language.clone();
                let message = diagnostic.message.clone();
                clickable_row(
                    format!("problem-{index}-{line}-{column}"),
                    ui_text_with(
                        &problem_language,
                        "ERROR · Ln {line}, Col {column}: {message}",
                        &[
                            ("{line}", &(line + 1).to_string()),
                            ("{column}", &(column + 1).to_string()),
                            ("{message}", &message),
                        ],
                    ),
                    cx.theme(),
                    Some(cx.theme().list_hover),
                    move |window, cx| {
                        let _ = problem_workspace.update(cx, |this, cx| {
                            if let Some(editor) =
                                this.active().map(|document| document.editor.clone())
                            {
                                editor.update(cx, |state, cx| {
                                    state.set_cursor_position(
                                        Position::new(
                                            line.try_into().unwrap_or(u32::MAX),
                                            column.try_into().unwrap_or(u32::MAX),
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
                .child(
                    div()
                        .flex_none()
                        .font_family(mono_font.clone())
                        .text_xs()
                        .text_color(muted_foreground)
                        .child(format!("Ln {}, Col {}", line + 1, column + 1)),
                )
            }))
                    ),
            );
        diagnostics_panel.into_any_element()
    }
}
