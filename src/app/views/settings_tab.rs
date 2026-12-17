//! Settings tab view.
//!
//! The page is a shell (header, search, section sidebar) plus one render
//! function per section. Controls save immediately: switches and pickers on
//! change, text fields on Enter or blur.
use super::*;
use gpui_kit::component::button::DropdownButton;

/// Number of theme previews shown per dark/light group before "Show all".
const THEME_PREVIEW_LIMIT: usize = 8;

impl Workspace {
    pub(crate) fn render_settings_tab(
        &mut self,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let settings_feedback = self.settings_feedback.clone();
        let workspace = cx.entity();
        let search = self
            .settings_search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let matching_sections: Vec<SettingsSection> = SettingsSection::all()
            .into_iter()
            .filter(|section| section_matches(*section, &search, &ui_language))
            .collect();

        let content: AnyElement = if !search.is_empty() {
            // Search results: stack every matching card, no sidebar needed.
            let cards: Vec<AnyElement> = matching_sections
                .iter()
                .map(|section| self.render_settings_section(*section, cx))
                .collect();
            if cards.is_empty() {
                v_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .py_10()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(ui_text_with(
                                &ui_language,
                                "No settings match \"{query}\"",
                                &[("{query}", search.as_str())],
                            )),
                    )
                    .child(
                        Button::new("settings-clear-search")
                            .label(ui_text(&ui_language, "Clear search"))
                            .ghost()
                            .on_click({
                                let workspace = workspace.clone();
                                move |_, window, cx| {
                                    let _ = workspace.update(cx, |this, cx| {
                                        this.settings_search_input.update(cx, |input, cx| {
                                            input.set_value("", window, cx);
                                        });
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                    .into_any_element()
            } else {
                v_flex().w_full().gap_4().children(cards).into_any_element()
            }
        } else {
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
                        .children(SettingsSection::all().into_iter().map(|section| {
                            let label = ui_text(&ui_language, section.label());
                            let selected = self.settings_section == section;
                            Button::new(format!("settings-section-{section:?}"))
                                .icon(section.icon())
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
                        .child(self.render_settings_section(self.settings_section, cx)),
                )
                .into_any_element()
        };

        let theme = cx.theme();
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
                            )
                            .child(
                                div().w(px(240.)).when(narrow, |this| this.w_full()).child(
                                    Input::new(&self.settings_search_input)
                                        .aria_label(ui_text(&ui_language, "Search settings"))
                                        .w_full(),
                                ),
                            ),
                    )
                    .when_some(settings_feedback, |this, feedback| {
                        this.child(if feedback.is_error {
                            Alert::error("settings-feedback", feedback.message).w_full()
                        } else {
                            Alert::success("settings-feedback", feedback.message).w_full()
                        })
                    })
                    .child(content),
            )
            .into_any_element()
    }

    fn render_settings_section(
        &mut self,
        section: SettingsSection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match section {
            SettingsSection::Appearance => self.render_appearance_settings(cx),
            SettingsSection::Interface => self.render_interface_settings(cx),
            SettingsSection::Editor => self.render_editor_settings(cx),
            SettingsSection::Requests => self.render_request_settings(cx),
            SettingsSection::Advanced => self.render_advanced_settings(cx),
        }
    }

    /// Section header row: title, subtitle and a restore-defaults action.
    fn settings_card_header(
        &self,
        theme: &Theme,
        section: SettingsSection,
        title: &str,
        subtitle: &str,
        workspace: &Entity<Workspace>,
    ) -> AnyElement {
        let ui_language = &self.settings.ui_language;
        let workspace = workspace.clone();
        h_flex()
            .w_full()
            .items_start()
            .justify_between()
            .gap_3()
            .child(settings_section_header(
                theme,
                ui_text(ui_language, title),
                ui_text(ui_language, subtitle),
            ))
            .child(
                Button::new(format!("settings-restore-{section:?}"))
                    .label(ui_text(ui_language, "Restore defaults"))
                    .ghost()
                    .small()
                    .accessibility_label(ui_text(ui_language, "Restore section defaults"))
                    .on_click(move |_, window, cx| {
                        let _ = workspace.update(cx, |this, cx| {
                            this.restore_settings_defaults(section, window, cx);
                        });
                    }),
            )
            .into_any_element()
    }

    fn render_appearance_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let theme = cx.theme();
        let workspace = cx.entity();
        let current_preset = ThemePreset::from_id(&self.settings.theme_preset)
            .unwrap_or(ThemePreset::VscodeDark);
        let filter = self
            .settings_theme_filter
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let show_all = self.settings_theme_show_all;

        let theme_group = |dark: bool, workspace: &Entity<Workspace>| {
            let mut presets: Vec<ThemePreset> = ThemePreset::all()
                .into_iter()
                .filter(|preset| preset.is_dark() == dark)
                .filter(|preset| {
                    filter.is_empty()
                        || preset.label().to_lowercase().contains(&filter)
                        || preset.id().contains(&filter)
                })
                .collect();
            let total = presets.len();
            if !show_all && filter.is_empty() {
                presets.truncate(THEME_PREVIEW_LIMIT);
            }
            v_flex()
                .w_full()
                .gap_2()
                .child(micro_label(
                    ui_text(
                        &ui_language,
                        if dark { "Dark themes" } else { "Light themes" },
                    ),
                    theme.muted_foreground,
                ))
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .gap_2()
                        .children(presets.into_iter().map(|preset| {
                            theme_preview_card(
                                preset,
                                preset == current_preset,
                                theme,
                                &ui_language,
                                (*workspace).clone(),
                            )
                        })),
                )
                .when(total == 0, |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(ui_text(&ui_language, "No themes match the filter")),
                    )
                })
                .into_any_element()
        };

        let dark_themes = theme_group(true, &workspace);
        let light_themes = theme_group(false, &workspace);
        let editor_theme_control = self.editor_theme_control(&workspace);
        let editor_theme_preview = self.editor_theme_preview(cx);
        let interface_theme = current_preset.label().to_string();
        let editor_theme_label = ThemePreset::from_id(&self.settings.editor_theme_preset)
            .map(|preset| preset.label().to_string())
            .unwrap_or_else(|| ui_text(&ui_language, "Follows interface theme"));

        panel_card(theme)
            .w_full()
            .gap_3()
            .p_4()
            .child(self.settings_card_header(
                theme,
                SettingsSection::Appearance,
                "Appearance",
                "Choose the interface theme, the editor theme and the language.",
                &workspace,
            ))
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
                            .child(ui_text_with(
                                &ui_language,
                                "Interface theme · {theme}",
                                &[("{theme}", &interface_theme)],
                            )),
                    )
                    .child(
                        Input::new(&self.settings_theme_filter)
                            .aria_label(ui_text(&ui_language, "Filter themes"))
                            .w(px(220.)),
                    )
                    .child(
                        Button::new("settings-toggle-all-themes")
                            .label(ui_text(
                                &ui_language,
                                if show_all { "Show fewer" } else { "Show all" },
                            ))
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings_theme_show_all = !this.settings_theme_show_all;
                                cx.notify();
                            })),
                    ),
            )
            .child(dark_themes)
            .child(light_themes)
            .child(div().w_full().h(px(1.)).bg(theme.border))
            .child(settings_row(
                theme,
                ui_text(&ui_language, "Editor theme"),
                Some(ui_text_with(
                    &ui_language,
                    "Theme used by code editors only · {theme}",
                    &[("{theme}", &editor_theme_label)],
                )),
                editor_theme_control,
            ))
            .child(editor_theme_preview)
            .into_any_element()
    }

    fn render_interface_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let workspace = cx.entity();
        let language_control = self.language_control(&workspace);
        let language_label = if self.settings.ui_language == "pseudo" {
            "⟦Pseudo⟧".to_string()
        } else {
            crate::i18n::language(&self.settings.ui_language)
                .native_name
                .to_string()
        };
        let show_preview = self.settings.show_preview;
        let preview_workspace = workspace.clone();
        let theme = cx.theme();

        panel_card(theme)
            .w_full()
            .gap_3()
            .p_4()
            .child(self.settings_card_header(
                theme,
                SettingsSection::Interface,
                "Interface",
                "Language and workspace layout.",
                &workspace,
            ))
            .child(settings_row(
                theme,
                ui_text(&ui_language, "Interface language"),
                Some(ui_text_with(
                    &ui_language,
                    "Choose the language used by the interface · {language}",
                    &[("{language}", &language_label)],
                )),
                language_control,
            ))
            .child(div().w_full().h(px(1.)).bg(theme.border))
            .child(settings_row(
                theme,
                ui_text(&ui_language, "Show preview pane"),
                Some(ui_text(
                    &ui_language,
                    "Open the documentation preview beside the editor.",
                )),
                Switch::new("settings-toggle-preview")
                    .checked(show_preview)
                    .accessibility_label(ui_text(&ui_language, "Show preview pane"))
                    .on_change(move |_, window, cx| {
                        let _ = preview_workspace.update(cx, |this, cx| {
                            this.on_toggle_preview(&TogglePreview, window, cx);
                        });
                    }),
            ))
            .into_any_element()
    }

    fn render_editor_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let vim_mode = self.settings.vim_mode;
        let vim_owns_ctrl = self.settings.vim_owns_ctrl_keys;
        let show_line_numbers = self.settings.show_line_numbers;
        let vim_workspace = cx.entity();
        let vim_ctrl_workspace = vim_workspace.clone();
        let line_numbers_workspace = vim_workspace.clone();
        let workspace = vim_workspace.clone();
        let highlight = self.editor_highlight_theme(cx);
        let preview_style = super::editor_pane::editor_input_style(cx, false, &highlight);
        self.settings_preview_editor.update(cx, |state, _| {
            state.set_editor_style(preview_style);
        });
        let theme = cx.theme();

        panel_card(theme)
            .w_full()
            .gap_3()
            .p_4()
            .child(self.settings_card_header(
                theme,
                SettingsSection::Editor,
                "Editor",
                "Display options, Vim behavior and typography.",
                &workspace,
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
                                                "Font size in pixels (10–24). Press Enter or leave the field to apply.",
                                            )),
                                    )
                                    .child(
                                        Input::new(&self.editor_font_size_input)
                                            .aria_label(ui_text(&ui_language, "Editor font size"))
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
                                        Input::new(&self.editor_line_spacing_input)
                                            .aria_label(ui_text(&ui_language, "Line spacing"))
                                            .w_full(),
                                    ),
                            ),
                    )
                    .child({
                        let font_size = self.settings.editor_font_size as f32;
                        let line_height =
                            font_size * self.settings.editor_line_spacing_percent as f32 / 100.;
                        let preview_height = (line_height * 8.0 + 20.0).clamp(150., 280.);
                        v_flex()
                            .w_full()
                            .gap_1()
                            .pt_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted_foreground)
                                    .child(ui_text(&ui_language, "Live preview")),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(preview_height))
                                    .rounded(theme.radius)
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(
                                        Editor::new(&self.settings_preview_editor)
                                            .bordered(false)
                                            .readonly(true)
                                            .text_size(px(font_size))
                                            .line_height(px(line_height))
                                            .aria_label(ui_text(&ui_language, "Editor live preview"))
                                            .size_full(),
                                    ),
                            )
                    }),
            )
            .into_any_element()
    }

    fn render_request_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let workspace = cx.entity();
        let theme = cx.theme();

        panel_card(theme)
            .w_full()
            .gap_3()
            .p_4()
            .child(self.settings_card_header(
                theme,
                SettingsSection::Requests,
                "Request behavior",
                "Validation and timeout defaults for API requests.",
                &workspace,
            ))
            .child(settings_row(
                theme,
                ui_text(&ui_language, "Validation size limit"),
                Some(ui_text(
                    &ui_language,
                    "Larger documents skip automatic validation. Choose 1–100 MiB; leave blank to keep the current value.",
                )),
                Input::new(&self.validation_limit_input)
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
                Input::new(&self.timeout_input)
                    .aria_label(ui_text(&ui_language, "Request timeout"))
                    .w(px(140.)),
            ))
            .into_any_element()
    }

    fn render_advanced_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let workspace = cx.entity();
        let theme = cx.theme();
        let settings_path = settings_path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| ui_text(&ui_language, "Unknown"));
        let vimrc_path = directories::UserDirs::new()
            .map(|dirs| dirs.home_dir().join(".vimcorerc").display().to_string())
            .unwrap_or_else(|| "~/.vimcorerc".to_string());

        panel_card(theme)
            .w_full()
            .gap_3()
            .p_4()
            .child(self.settings_card_header(
                theme,
                SettingsSection::Advanced,
                "Advanced",
                "Config file locations and diagnostics.",
                &workspace,
            ))
            .child(settings_row(
                theme,
                ui_text(&ui_language, "Settings file"),
                Some(settings_path.clone()),
                Button::new("settings-copy-path")
                    .label(ui_text(&ui_language, "Copy path"))
                    .ghost()
                    .small()
                    .on_click({
                        let settings_path = settings_path.clone();
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(settings_path.clone()));
                        }
                    }),
            ))
            .child(settings_row(
                theme,
                ui_text(&ui_language, "Vim configuration"),
                Some(vimrc_path),
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(ui_text(&ui_language, "Reloaded when the file changes")),
            ))
            .child(settings_row(
                theme,
                ui_text(&ui_language, "Ambiguous mapping timeout"),
                Some(ui_text(
                    &ui_language,
                    "How long Vim waits for the rest of a mapping (100–5000 ms). Press Enter or leave the field to apply.",
                )),
                Input::new(&self.vim_timeout_input)
                    .aria_label(ui_text(&ui_language, "Ambiguous mapping timeout"))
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
                                "Restoring a section resets its settings to their defaults.",
                            )),
                    )
                    .child(
                        Button::new("settings-restore-all")
                            .label(ui_text(&ui_language, "Restore all settings"))
                            .small()
                            .on_click(move |_, window, cx| {
                                let _ = workspace.update(cx, |this, cx| {
                                    for section in SettingsSection::all() {
                                        this.restore_settings_defaults(section, window, cx);
                                    }
                                });
                            }),
                    ),
            )
            .into_any_element()
    }

    /// Language picker: a dropdown listing every registered locale by its
    /// native name.
    fn language_control(&self, workspace: &Entity<Workspace>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let current = ui_language.clone();
        let workspace = workspace.clone();
        let current_name = if current == "pseudo" {
            "⟦Pseudo⟧".to_string()
        } else {
            crate::i18n::language(&current).native_name.to_string()
        };
        DropdownButton::new("settings-language-menu")
            .button(
                Button::new("settings-language")
                    .label(current_name)
                    .ghost()
                    .min_w(px(180.)),
            )
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                let mut menu = menu.accessibility_label(ui_text(
                    &ui_language,
                    "Interface language",
                ));
                for language in crate::i18n::selectable_languages() {
                    let code = language.code;
                    let workspace = workspace.clone();
                    let selected = code == current;
                    let label = if language.english_name == language.native_name {
                        language.native_name.to_string()
                    } else {
                        format!("{} · {}", language.native_name, language.english_name)
                    };
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(selected)
                            .on_click(move |_, _, cx| {
                                let _ = workspace
                                    .update(cx, |this, cx| this.on_set_ui_language(code, cx));
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    /// Editor theme picker: "match interface" plus every preset.
    fn editor_theme_control(&self, workspace: &Entity<Workspace>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let current = self.settings.editor_theme_preset.clone();
        let workspace = workspace.clone();
        let label = ThemePreset::from_id(&current)
            .map(|preset| preset.label().to_string())
            .unwrap_or_else(|| ui_text(&ui_language, "Follows interface theme"));
        DropdownButton::new("settings-editor-theme-menu")
            .button(
                Button::new("settings-editor-theme")
                    .label(label)
                    .ghost()
                    .min_w(px(180.)),
            )
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                let mut menu = menu.accessibility_label(ui_text(
                    &ui_language,
                    "Editor theme",
                ));
                let match_workspace = workspace.clone();
                menu = menu.item(
                    PopupMenuItem::new(ui_text(&ui_language, "Match interface theme"))
                        .checked(current.is_empty())
                        .on_click(move |_, _, cx| {
                            let _ = match_workspace
                                .update(cx, |this, cx| this.on_select_editor_theme(None, cx));
                        }),
                );
                menu = menu.separator();
                for preset in ThemePreset::all() {
                    let workspace = workspace.clone();
                    let selected = preset.id() == current;
                    menu = menu.item(
                        PopupMenuItem::new(preset.label())
                            .checked(selected)
                            .on_click(move |_, _, cx| {
                                let _ = workspace.update(cx, |this, cx| {
                                    this.on_select_editor_theme(Some(preset), cx)
                                });
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    /// Small live code sample rendered with the chosen editor theme.
    fn editor_theme_preview(&self, cx: &App) -> AnyElement {
        let highlight = self.editor_highlight_theme(cx);
        let style = &highlight.style;
        let background = style
            .editor_background
            .unwrap_or_else(|| cx.theme().input_background());
        let foreground = style.editor_foreground.unwrap_or(cx.theme().foreground);
        let token = |name: &str, fallback: Hsla| {
            style
                .syntax
                .style(name)
                .and_then(|style| style.color)
                .unwrap_or(fallback)
        };
        let comment = token("comment", cx.theme().muted_foreground);
        let keyword = token("keyword", cx.theme().blue);
        let string = token("string", cx.theme().green);
        let property = token("property", foreground);
        let line = |number: usize, spans: Vec<(&'static str, Hsla)>| {
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .w(px(18.))
                        .text_right()
                        .text_color(cx.theme().muted_foreground)
                        .child(number.to_string()),
                )
                .child(h_flex().gap_1().children(spans.into_iter().map(|(text, color)| {
                    div().text_color(color).child(text)
                })))
        };
        v_flex()
            .w_full()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(background)
            .px_2()
            .py_1p5()
            .text_xs()
            .font_family(cx.theme().mono_font_family.clone())
            .child(line(1, vec![("# Pet Store API", comment)]))
            .child(line(
                2,
                vec![("openapi", property), (": ", foreground), ("3.1.0", string)],
            ))
            .child(line(3, vec![("paths", property), (": {}", foreground)]))
            .child(line(
                4,
                vec![("  /pets", string), (":", foreground), (" get", keyword)],
            ))
            .into_any_element()
    }
}

impl SettingsSection {
    fn all() -> [Self; 5] {
        [
            Self::Appearance,
            Self::Interface,
            Self::Editor,
            Self::Requests,
            Self::Advanced,
        ]
    }

    fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Interface => "Interface",
            Self::Editor => "Editor",
            Self::Requests => "Request behavior",
            Self::Advanced => "Advanced",
        }
    }

    fn icon(self) -> assets::IconName {
        match self {
            Self::Appearance => assets::IconName::Palette,
            Self::Interface => assets::IconName::Languages,
            Self::Editor => assets::IconName::FileCode,
            Self::Requests => assets::IconName::Gauge,
            Self::Advanced => assets::IconName::Cog,
        }
    }

    /// English keywords that the settings search matches in addition to the
    /// localized title.
    fn keywords(self) -> &'static str {
        match self {
            Self::Appearance => {
                "theme appearance color colors dark light editor theme language font"
            }
            Self::Interface => "language locale interface preview layout pane",
            Self::Editor => "editor font size line spacing vim ctrl line numbers typography",
            Self::Requests => "request validation limit timeout http save",
            Self::Advanced => "advanced config settings file vimrc path defaults restore diagnostics",
        }
    }
}

fn section_matches(section: SettingsSection, query: &str, ui_language: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let title = ui_text(ui_language, section.label()).to_lowercase();
    let haystack = format!("{} {}", title, section.keywords());
    // Every word must appear somewhere: "editor theme" matches Appearance
    // through its keywords even though the title does not contain it.
    query
        .split_whitespace()
        .all(|word| haystack.contains(word))
}
