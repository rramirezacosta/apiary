//! Settings tab view.
use super::*;

impl Workspace {
        pub(crate) fn render_settings_tab(&mut self, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
            let editor_font_size_input = self.editor_font_size_input.clone();
            let editor_line_spacing_input = self.editor_line_spacing_input.clone();
            let validation_limit_input = self.validation_limit_input.clone();
            let timeout_input = self.timeout_input.clone();
            let workspace = cx.entity();
            let dark_theme = self.settings.dark_theme;
            let vim_mode = self.settings.vim_mode;
            let vim_owns_ctrl = self.settings.vim_owns_ctrl_keys;
            let show_line_numbers = self.settings.show_line_numbers;
            let ui_language = self.settings.ui_language.clone();
            let settings_feedback = self.settings_feedback.clone();
            let language_is_spanish = ui_language == "es";
            let theme = cx.theme();
            let theme_workspace = workspace.clone();
            let english_workspace = workspace.clone();
            let spanish_workspace = workspace.clone();
            let vim_workspace = workspace.clone();
            let vim_ctrl_workspace = workspace.clone();
            let line_numbers_workspace = workspace.clone();
            let typography_workspace = workspace.clone();
            let limits_workspace = workspace.clone();

            let appearance_card = panel_card(theme)
                .w_full()
                .gap_3()
                .p_4()
                .child(settings_section_header(
                    theme,
                    ui_text(&ui_language, "Appearance"),
                    ui_text(
                        &ui_language,
                        "Theme is saved automatically.",
                    ),
                ))
                .child({
                    let current_preset = ThemePreset::from_id(&self.settings.theme_preset)
                        .unwrap_or(if dark_theme {
                            ThemePreset::VscodeDark
                        } else {
                            ThemePreset::VscodeLight
                        });
                    v_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(ui_text(&ui_language, "Theme")),
                        )
                        .child(
                            v_flex()
                                .w_full()
                                .gap_2()
                                .child(micro_label(
                                    ui_text(&ui_language, "Dark themes"),
                                    theme.muted_foreground,
                                ))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .flex_wrap()
                                        .gap_2()
                                        .children(ThemePreset::all().iter().filter(|preset| preset.is_dark()).map(|preset| {
                                            theme_preview_card(
                                                *preset,
                                                *preset == current_preset,
                                                theme,
                                                &ui_language,
                                                theme_workspace.clone(),
                                            )
                                        })),
                                )
                                .child(micro_label(
                                    ui_text(&ui_language, "Light themes"),
                                    theme.muted_foreground,
                                ))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .flex_wrap()
                                        .gap_2()
                                        .children(ThemePreset::all().iter().filter(|preset| !preset.is_dark()).map(|preset| {
                                            theme_preview_card(
                                                *preset,
                                                *preset == current_preset,
                                                theme,
                                                &ui_language,
                                                theme_workspace.clone(),
                                            )
                                        })),
                                ),
                        )
                });

            let interface_card = panel_card(theme)
                .w_full()
                .gap_3()
                .p_4()
                .child(settings_section_header(
                    theme,
                    ui_text(&ui_language, "Interface"),
                    ui_text(
                        &ui_language,
                        "Interface language is saved automatically.",
                    ),
                ))
                .child(settings_row(
                    theme,
                    ui_text(&ui_language, "Interface language"),
                    Some(ui_text(
                        &ui_language,
                        "Choose the language used by the interface.",
                    )),
                    settings_segmented_control(
                        theme,
                        [
                            Button::new("settings-language-en")
                                .label("English")
                                .ghost()
                                .selected(!language_is_spanish)
                                .aria_selected(!language_is_spanish)
                                .min_w(px(108.))
                                .on_click(move |_, _, cx| {
                                    let _ = english_workspace.update(cx, |this, cx| {
                                        this.on_set_ui_language("en", cx);
                                    });
                                }),
                            Button::new("settings-language-es")
                                .label("Español")
                                .ghost()
                                .selected(language_is_spanish)
                                .aria_selected(language_is_spanish)
                                .min_w(px(108.))
                                .on_click(move |_, _, cx| {
                                    let _ = spanish_workspace.update(cx, |this, cx| {
                                        this.on_set_ui_language("es", cx);
                                    });
                                }),
                        ],
                    ),
                ));

            let editor_card = panel_card(theme)
                .w_full()
                .gap_3()
                .p_4()
                .child(settings_section_header(
                    theme,
                    ui_text(&ui_language, "Editor"),
                    ui_text(
                        &ui_language,
                        "Vim mode and line numbers are saved automatically; apply typography changes below.",
                    ),
                ))
                .child(settings_row(
                    theme,
                    ui_text(&ui_language, "Vim mode"),
                    Some(ui_text(
                        &ui_language,
                        "Use Vim-style normal and insert modes in the editor.",
                    )),
                    Switch::new("settings-toggle-vim")
                        .checked(vim_mode)
                        .accessibility_label(ui_text(&ui_language, "Vim mode"))
                        .on_change(move |_, window, cx| {
                            let _ = vim_workspace.update(cx, |this, cx| {
                                this.on_toggle_vim_mode(window, cx);
                            });
                        }),
                ))
                .child(settings_row(
                    theme,
                    ui_text(&ui_language, "Vim owns Ctrl keys"),
                    Some(ui_text(
                        &ui_language,
                        "In insert mode, Ctrl chords like Ctrl-w and Ctrl-r reach Vim; clipboard and undo chords stay with the editor.",
                    )),
                    Switch::new("settings-toggle-vim-ctrl")
                        .checked(vim_owns_ctrl)
                        .accessibility_label(ui_text(&ui_language, "Vim owns Ctrl keys"))
                        .on_change(move |_, _, cx| {
                            let _ = vim_ctrl_workspace.update(cx, |this, cx| {
                                this.on_toggle_vim_ctrl_keys(cx);
                            });
                        }),
                ))
                .child(settings_row(
                    theme,
                    ui_text(&ui_language, "Show line numbers"),
                    Some(ui_text(
                        &ui_language,
                        "Show line numbers in document and request-body editors.",
                    )),
                    Switch::new("settings-toggle-line-numbers")
                        .checked(show_line_numbers)
                        .accessibility_label(ui_text(&ui_language, "Show line numbers"))
                        .on_change(move |_, window, cx| {
                            let _ = line_numbers_workspace.update(cx, |this, cx| {
                                this.on_toggle_line_numbers(window, cx);
                            });
                        }),
                ))
                .child(div().w_full().h(px(1.)).bg(theme.border))
                .child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.muted_foreground)
                                .child(ui_text(&ui_language, "Typography")),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .items_start()
                                .gap_3()
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(ui_text(&ui_language, "Editor font size")),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(ui_text(
                                                    &ui_language,
                                                    "Font size in pixels (10–24).",
                                                )),
                                        )
                                        .child(
                                            Input::new(&editor_font_size_input)
                                                .aria_label(ui_text(
                                                    &ui_language,
                                                    "Editor font size",
                                                ))
                                                .w_full(),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(ui_text(&ui_language, "Line spacing")),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(ui_text(
                                                    &ui_language,
                                                    "Line height as a percentage of the font size (100–200).",
                                                )),
                                        )
                                        .child(
                                            Input::new(&editor_line_spacing_input)
                                                .aria_label(ui_text(&ui_language, "Line spacing"))
                                                .w_full(),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    div()
                                        .flex_1()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(ui_text(
                                            &ui_language,
                                            "Saved when you choose Apply typography.",
                                        )),
                                )
                                .child(
                                    Button::new("apply-editor-typography")
                                        .label(ui_text(&ui_language, "Apply typography"))
                                        .primary()
                                        .on_click(move |_, _, cx| {
                                            let _ = typography_workspace.update(cx, |this, cx| {
                                                this.apply_editor_appearance(cx);
                                            });
                                        }),
                                ),
                        ),
                );

            let request_card = panel_card(theme)
                .w_full()
                .gap_3()
                .p_4()
                .child(settings_section_header(
                    theme,
                    ui_text(&ui_language, "Request behavior"),
                    ui_text(
                        &ui_language,
                        "Configure validation and timeout defaults for API requests.",
                    ),
                ))
                .child(settings_row(
                    theme,
                    ui_text(&ui_language, "Validation size limit"),
                    Some(ui_text(
                        &ui_language,
                        "Larger documents skip automatic validation. Choose 1–100 MiB; leave blank to keep the current value.",
                    )),
                    Input::new(&validation_limit_input)
                        .aria_label(ui_text(&ui_language, "Validation size limit"))
                        .w(px(140.)),
                ))
                .child(settings_row(
                    theme,
                    ui_text(&ui_language, "Request timeout"),
                    Some(ui_text(
                        &ui_language,
                        "Maximum time to wait for an API response. Choose 1–300 seconds; leave blank to keep the current value.",
                    )),
                    Input::new(&timeout_input)
                        .aria_label(ui_text(&ui_language, "Request timeout"))
                        .w(px(140.)),
                ))
                .child(div().w_full().h(px(1.)).bg(theme.border))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(ui_text(
                                    &ui_language,
                                    "Saved when you choose Save settings.",
                                )),
                        )
                        .child(
                            Button::new("apply-limits")
                                .label(ui_text(&ui_language, "Save settings"))
                                .primary()
                                .on_click(move |_, _, cx| {
                                    let _ = limits_workspace.update(cx, |this, cx| {
                                        this.apply_limits(cx);
                                    });
                                }),
                        ),
                );

            v_flex()
                .size_full()
                .items_center()
                .bg(theme.background)
                .child(
                    v_flex()
                        .w_full()
                        .max_w(px(980.))
                        .flex_1()
                        .min_h_0()
                        .gap_4()
                        .px_6()
                        .pt_6()
                        .pb_6()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .rounded(theme.radius_lg)
                                        .border_1()
                                        .border_color(theme.border)
                                        .bg(theme.muted)
                                        .p_2()
                                        .child(
                                            Icon::new(assets::IconName::Cog)
                                                .small()
                                                .text_color(theme.blue),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .text_xl()
                                                .font_weight(FontWeight::BOLD)
                                                .child(ui_text(&ui_language, "Settings")),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(theme.muted_foreground)
                                                .child(ui_text(
                                                    &ui_language,
                                                    "Personalize the interface and workspace.",
                                                )),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(ui_text(
                                    &ui_language,
                                    "Theme, language, Vim mode, and line numbers save automatically; typography and request limits save when applied.",
                                )),
                        )
                        .when_some(settings_feedback, |this, feedback| {
                            this.child(if feedback.is_error {
                                Alert::error("settings-feedback", feedback.message).w_full()
                            } else {
                                Alert::success("settings-feedback", feedback.message).w_full()
                            })
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .flex_1()
                                .min_h_0()
                                .items_start()
                                .gap_6()
                                .when(narrow, |this| this.flex_col().gap_3())
                                .child(
                                    v_flex()
                                        .w(px(180.))
                                        .when(narrow, |this| {
                                            this.w_full().flex_row().flex_wrap().gap_1()
                                        })
                                        .flex_none()
                                        .gap_1()
                                        .pt_1()
                                        .children([
                                            (
                                                SettingsSection::Appearance,
                                                assets::IconName::Palette,
                                                "Appearance",
                                            ),
                                            (
                                                SettingsSection::Interface,
                                                assets::IconName::Languages,
                                                "Interface",
                                            ),
                                            (
                                                SettingsSection::Editor,
                                                assets::IconName::FileCode,
                                                "Editor",
                                            ),
                                            (
                                                SettingsSection::Requests,
                                                assets::IconName::Gauge,
                                                "Request behavior",
                                            ),
                                        ].into_iter().map(|(section, icon, label)| {
                                            let label = ui_text(&ui_language, label);
                                            let selected = self.settings_section == section;
                                            Button::new(format!("settings-section-{section:?}"))
                                                .icon(icon)
                                                .label(label.clone())
                                                .ghost()
                                                .selected(selected)
                                                .aria_selected(selected)
                                                .when(!narrow, |button| button.w_full())
                                                .accessibility_label(label)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.settings_section = section;
                                                    cx.notify();
                                                }))
                                        })),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .when(narrow, |this| this.w_full())
                                        .overflow_y_scrollbar()
                                        .child(match self.settings_section {
                                            SettingsSection::Appearance => appearance_card,
                                            SettingsSection::Interface => interface_card,
                                            SettingsSection::Editor => editor_card,
                                            SettingsSection::Requests => request_card,
                                        }),
                                ),
                        ),
                )
                .into_any_element()
        }
}
