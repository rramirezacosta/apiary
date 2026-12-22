//! Bottom status bar: document state, Vim mode, format and problems toggles.

use super::*;
use gpui_kit::component::{spinner::Spinner, tooltip::Tooltip};

impl Workspace {
    pub(crate) fn render_status_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let compact_status_bar = window.bounds().size.width.as_f32() < breakpoint::NARROW;
        let tight_status_bar = window.bounds().size.width.as_f32() < breakpoint::COMPACT_TOOLBAR;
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
        let document_active = self.document_tab_is_active();
        let active_request_info = if !self.settings_tab_active {
            self.active_request_tab.and_then(|tab_id| {
                self.request_tabs.iter().find(|tab| tab.id == tab_id).map(|tab| {
                    let parsed = if tab.request_result.trim().is_empty() {
                        None
                    } else {
                        Some(parse_response(&tab.request_result))
                    };
                    let status_code = parsed
                        .as_ref()
                        .and_then(|r| r.status_code().map(str::to_string));
                    let elapsed = parsed.as_ref().and_then(|r| r.metrics.first().cloned());
                    let in_flight = tab.active_request.is_some() || tab.sse_streaming;
                    (tab.method.clone(), status_code, elapsed, in_flight)
                })
            })
        } else {
            None
        };
        let active_env_name = self.settings.active_environment.clone();
        let env_names: Vec<String> = self
            .settings
            .environments
            .iter()
            .map(|env| env.name.clone())
            .collect();
        let send_hint = if cx.platform_info().is_mac() {
            "⌘Enter"
        } else {
            "Ctrl+Enter"
        };
        let editor_status = if document_active {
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
        } else {
            String::new()
        };
                h_flex()
                    .id("status-bar")
                    .w_full()
                    .h(px(chrome::STATUS_BAR))
                    .items_center()
                    .justify_between()
                    .gap_2()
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
                            .flex_shrink(0.)
                            .when_some(active_request_info, |this, (method, status_code, elapsed, in_flight)| {
                                let elapsed = elapsed.filter(|_| !compact_status_bar);
                                this.when(!tight_status_bar, |this| {
                                    this.child(
                                        method_badge(&method, cx.theme())
                                            .px_1p5()
                                            .py_0p5(),
                                    )
                                })
                                .when(!tight_status_bar && !env_names.is_empty(), |this| {
                                    let env_ws = workspace_entity.clone();
                                    let manage_ws = workspace_entity.clone();
                                    let current_env = active_env_name.clone();
                                    let names = env_names.clone();
                                    let menu_lang = ui_language.clone();
                                    let env_label = if active_env_name.is_empty() {
                                        ui_text(&ui_language, "No environment")
                                    } else if compact_status_bar {
                                        active_env_name.clone()
                                    } else {
                                        format!(
                                            "{}: {}",
                                            ui_text(&ui_language, "Env"),
                                            active_env_name
                                        )
                                    };
                                    this.child(
                                        Button::new("status-bar-env-switcher")
                                            .label(env_label)
                                            .ghost()
                                            .xsmall()
                                            .dropdown_caret(true)
                                            .tooltip(ui_text(&ui_language, "Active environment"))
                                            .accessibility_label(ui_text(
                                                &ui_language,
                                                "Active environment",
                                            ))
                                            .dropdown_menu_with_anchor(
                                                Anchor::BottomRight,
                                                move |mut menu, _, _| {
                                                    for name in &names {
                                                        let ws = env_ws.clone();
                                                        let value = name.clone();
                                                        menu = menu.item(
                                                            PopupMenuItem::new(name.clone())
                                                                .checked(current_env == *name)
                                                                .on_click(move |_, _, app| {
                                                                    let _ = ws.update(
                                                                        app,
                                                                        |this, cx| {
                                                                            this.set_active_environment(
                                                                                value.clone(),
                                                                                cx,
                                                                            );
                                                                        },
                                                                    );
                                                                }),
                                                        );
                                                    }
                                                    let ws = manage_ws.clone();
                                                    menu.separator().item(
                                                        PopupMenuItem::new(ui_text(
                                                            &menu_lang,
                                                            "Manage environments…",
                                                        ))
                                                        .on_click(move |_, _, app| {
                                                            let _ = ws.update(app, |this, cx| {
                                                                this.open_settings_section(
                                                                    SettingsSection::Requests,
                                                                    cx,
                                                                );
                                                            });
                                                        }),
                                                    )
                                                },
                                            ),
                                    )
                                })
                                .when(in_flight, |this| {
                                    this.child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .text_xs()
                                            .text_color(cx.theme().blue)
                                            .child(Spinner::new().xsmall().color(cx.theme().blue))
                                            .when(!compact_status_bar, |this| {
                                                this.child(ui_text(&ui_language, "Sending…"))
                                            }),
                                    )
                                })
                                .when_some(status_code, |this, code| {
                                    let color = status_color(&code, cx.theme());
                                    let protocol = if method.eq_ignore_ascii_case("grpc") {
                                        "GRPC"
                                    } else {
                                        "HTTP"
                                    };
                                    this.child(status_chip(format!("{protocol} {code}"), color))
                                })
                                .when_some(elapsed, |this, ms| {
                                    let (formatted, _) =
                                        crate::response::format_response_metric(&ms);
                                    this.child(
                                        div()
                                            .text_xs()
                                            .font_features(tabular_numbers())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(formatted),
                                    )
                                })
                                .when(!compact_status_bar, |this| {
                                    this.child(
                                        h_flex()
                                            .items_center()
                                            .gap_1()
                                            .child(Kbd::label(send_hint))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(ui_text(&ui_language, "Send")),
                                            ),
                                    )
                                })
                            })
                            .when(document_active, |this| {
                                this.when(self.settings.vim_mode, |this| {
                                    let indicator = vim_summary
                                        .as_ref()
                                        .map(|summary| summary.indicator)
                                        .unwrap_or("");
                                    let vim_mode_label = if indicator.is_empty() {
                                        "NORMAL"
                                    } else {
                                        indicator
                                    };
                                    let vim_replace = vim_summary
                                        .as_ref()
                                        .is_some_and(|summary| summary.replace);
                                    let vim_showcmd = vim_summary
                                        .as_ref()
                                        .is_none_or(|summary| summary.options.showcmd);
                                    let vim_showmode = vim_summary
                                        .as_ref()
                                        .is_none_or(|summary| summary.options.showmode);
                                    let vim_pending = vim_summary
                                        .as_ref()
                                        .filter(|summary| !summary.visual)
                                        .map(|summary| summary.showcmd.clone())
                                        .unwrap_or_default();
                                    let vim_macro = vim_summary
                                        .as_ref()
                                        .and_then(|summary| summary.macro_recording);
                                    let vim_held = vim_summary
                                        .as_ref()
                                        .map(|summary| summary.pending_prefix.clone())
                                        .unwrap_or_default();
                                    let vim_cmdline = vim_summary
                                        .as_ref()
                                        .is_some_and(|summary| summary.command_line.is_some());
                                    let mode_color = if vim_replace {
                                        cx.theme().red
                                    } else if vim_visual {
                                        cx.theme().yellow
                                    } else if vim_insert || vim_cmdline {
                                        cx.theme().blue
                                    } else {
                                        cx.theme().muted_foreground
                                    };
                                    let vim_aria = if vim_replace {
                                        ui_text(&ui_language, "Vim replace mode, activate to open Vim settings")
                                    } else if vim_cmdline {
                                        ui_text(&ui_language, "Vim command mode, activate to open Vim settings")
                                    } else if vim_insert {
                                        ui_text(&ui_language, "Vim insert mode, activate to open Vim settings")
                                    } else if vim_visual {
                                        ui_text(&ui_language, "Vim visual mode, activate to open Vim settings")
                                    } else {
                                        ui_text(&ui_language, "Vim normal mode, activate to open Vim settings")
                                    };
                                    let vim_workspace = cx.entity();
                                    // The command line owns the bottom row while it is
                                    // open: Vim hides the mode indicator there.
                                    this.when(vim_showmode && !vim_cmdline, |this| {
                                        this.child(
                                            clickable_row(
                                                "vim-mode-pill",
                                                vim_aria,
                                                cx.theme(),
                                                None,
                                                move |_window, cx| {
                                                    let _ = vim_workspace.update(cx, |this, cx| {
                                                        this.open_settings_section(
                                                            SettingsSection::Editor,
                                                            cx,
                                                        );
                                                    });
                                                },
                                            )
                                            .flex_none()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(mode_color.opacity(0.16))
                                            .text_color(mode_color)
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .child(vim_mode_label),
                                        )
                                    })
                                    .when(vim_showcmd && !vim_pending.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .flex_none()
                                                .text_xs()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_color(cx.theme().muted_foreground)
                                                .child(vim_pending),
                                        )
                                    })
                                    .when(!vim_held.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .flex_none()
                                                .text_xs()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_color(cx.theme().muted_foreground)
                                                .child(format!("…{vim_held}")),
                                        )
                                    })
                                    .when_some(vim_macro, |this, register| {
                                        this.child(
                                            h_flex()
                                                .flex_none()
                                                .items_center()
                                                .gap_1()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(cx.theme().red)
                                                .child(
                                                    div()
                                                        .size(px(chrome::STATUS_DOT))
                                                        .rounded_full()
                                                        .bg(cx.theme().red),
                                                )
                                                .child(format!("REC @{register}")),
                                        )
                                    })
                                })
                                .when(!compact_status_bar, |this| {
                                    this.when_some(spec_short, |this, version| {
                                        this.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(version),
                                        )
                                    })
                                })
                                .child(
                                    div()
                                        .text_xs()
                                        .font_features(tabular_numbers())
                                        .text_color(cx.theme().muted_foreground)
                                        .child(editor_status.clone()),
                                )
                                .child(toolbar_divider(cx.theme()))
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
                                )
                            }),
                    )
            .into_any_element()
    }
}
