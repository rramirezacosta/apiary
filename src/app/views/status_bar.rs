//! Bottom status bar: document state, Vim mode, format and problems toggles.

use super::*;
use gpui_kit::component::tooltip::Tooltip;

impl Workspace {
    pub(crate) fn render_status_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let workspace_entity = cx.entity();
        let window_corners = window_corner_radii(window, cx);
        let document_language = self
            .active()
            .map(|document| document.language)
            .unwrap_or("yaml");
        let vim_summary = self
            .active()
            .map(|document| document.vim_engine.summary());
        let vim_insert = vim_summary.as_ref().is_some_and(|summary| summary.insert);
        let vim_visual = vim_summary.as_ref().is_some_and(|summary| summary.visual);
        let vim_visual_linewise = vim_summary
            .as_ref()
            .is_some_and(|summary| summary.visual_linewise);
        let spec_short = self
            .active()
            .and_then(|document| document.spec_document.as_ref())
            .map(|spec| spec.version_label());
        let diagnostics_count = self
            .active()
            .map(|document| document.spec_diagnostics.len())
            .unwrap_or(0);
        let validation = validation_indicator(
            self.active()
                .map(|document| document.validation_state)
                .unwrap_or_default(),
            diagnostics_count,
            &ui_language,
            cx.theme(),
        );
        let editor_status = {
            let Some(editor) = self.active().map(|document| document.editor.clone()) else {
                return div().into_any_element();
            };
            let cursor = editor.read(cx).cursor_position();
            let selected_chars = {
                let range = editor.read(cx).selected_range();
                let value = editor.read(cx).value().to_string();
                let start = range.start.min(range.end);
                let end = range.start.max(range.end);
                value
                    .get(start..end)
                    .map(|selected| selected.chars().count())
                    .unwrap_or(0)
            };
            if selected_chars > 0 {
                format!(
                    "Ln {}, Col {} · {} {}",
                    cursor.line + 1,
                    cursor.character + 1,
                    selected_chars,
                    ui_text(&ui_language, "selected")
                )
            } else {
                format!("Ln {}, Col {}", cursor.line + 1, cursor.character + 1)
            }
        };
                h_flex()
                    .id("status-bar")
                    .w_full()
                    .h(px(chrome::STATUS_BAR))
                    .items_center()
                    .justify_between()
                    .px_3()
                    .border_t_1()
                    .border_color(cx.theme().status_bar_border)
                    .bg(cx.theme().status_bar)
                    .rounded_bl(window_corners.bottom_left)
                    .rounded_br(window_corners.bottom_right)
                    .role(Role::Status)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(ui_text(&self.settings.ui_language, &self.status)),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .when(!self.welcome_screen && !self.settings_tab_active, |this| {
                                this.when(self.settings.vim_mode, |this| {
                                    let vim_mode_label = if vim_insert {
                                        "INSERT"
                                    } else if vim_visual && vim_visual_linewise {
                                        "V-LINE"
                                    } else if vim_visual {
                                        "VISUAL"
                                    } else {
                                        "NORMAL"
                                    };
                                    let vim_aria = if vim_insert {
                                        ui_text(&ui_language, "Vim insert mode, activate to toggle Vim mode")
                                    } else if vim_visual {
                                        ui_text(&ui_language, "Vim visual mode, activate to toggle Vim mode")
                                    } else {
                                        ui_text(&ui_language, "Vim normal mode, activate to toggle Vim mode")
                                    };
                                    let vim_workspace = cx.entity();
                                    this.child(
                                        clickable_row(
                                            "vim-mode-pill",
                                            vim_aria,
                                            cx.theme(),
                                            None,
                                            move |window, cx| {
                                                let _ = vim_workspace.update(cx, |this, cx| {
                                                    this.on_toggle_vim_mode(window, cx);
                                                });
                                            },
                                        )
                                        .flex_none()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(if vim_insert || vim_visual {
                                            cx.theme().blue.opacity(0.18)
                                        } else {
                                            cx.theme().muted
                                        })
                                        .text_color(if vim_insert || vim_visual {
                                            cx.theme().blue
                                        } else {
                                            cx.theme().muted_foreground
                                        })
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .child(vim_mode_label),
                                    )
                                })
                                .when_some(spec_short, |this, version| {
                                    this.child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(version),
                                    )
                                })
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(editor_status.clone()),
                                )
                                .child(
                                    Button::new("status-document-language")
                                        .label(document_language.to_uppercase())
                                        .ghost()
                                        .small()
                                        .accessibility_label(ui_text(
                                            &ui_language,
                                            "Document format, activate to convert",
                                        ))
                                        .tooltip(ui_text(&ui_language, "Convert document format"))
                                        .dropdown_menu_with_anchor(Anchor::BottomRight, {
                                            let workspace = workspace_entity.clone();
                                            let menu_language = ui_language.clone();
                                            let current = document_language;
                                            move |menu, _, _| {
                                                format_menu(
                                                    menu,
                                                    workspace.clone(),
                                                    &menu_language,
                                                    current,
                                                )
                                            }
                                        }),
                                )
                            })
                            .child(
                                // Display-only: the toolbar validation control
                                // is the single interactive Problems toggle.
                                h_flex()
                                    .id("validation-status")
                                    .flex_none()
                                    .items_center()
                                    .gap_1()
                                    .tooltip({
                                        let tooltip = validation.tooltip.clone();
                                        move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx)
                                    })
                                    .child(
                                        Icon::new(validation.icon)
                                            .flex_none()
                                            .small()
                                            .text_color(validation.color),
                                    )
                                    .when(!validation.label.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .text_xs()
                                                .text_color(validation.color)
                                                .child(validation.label.clone()),
                                        )
                                    }),
                            ),
                    )
            .into_any_element()
    }
}
