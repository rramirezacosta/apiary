//! Settings tab view.
//!
//! The page is a shell (header, search, section sidebar) plus one render
//! function per section. Controls save immediately: switches, steppers, and
//! pickers on change, text fields on Enter or blur.
use super::*;
use gpui_kit::component::button::DropdownButton;

/// Number of theme previews shown per dark/light group before "Show all"
/// (2 full rows of 5 cards).
const THEME_PREVIEW_LIMIT: usize = 10;

/// Checks whether a single setting matches `query` (lowercased, trimmed) in
/// either English or the active `ui_language`.
fn setting_matches(
    query: &str,
    ui_language: &str,
    title: &str,
    description: &str,
    extra_keywords: &str,
) -> bool {
    if query.is_empty() {
        return true;
    }
    let localized_title = ui_text(ui_language, title).to_lowercase();
    let localized_desc = ui_text(ui_language, description).to_lowercase();
    let haystack = format!(
        "{} {} {} {} {}",
        title.to_lowercase(),
        description.to_lowercase(),
        localized_title,
        localized_desc,
        extra_keywords.to_lowercase(),
    );
    query.split_whitespace().all(|word| haystack.contains(word))
}

/// Reusable `-` / editable value / `+` numeric stepper (no duplicate value pill).
#[allow(clippy::too_many_arguments)]
fn numeric_stepper(
    id_prefix: &'static str,
    input: &Entity<InputState>,
    aria_label: String,
    _value_label: String,
    can_decrement: bool,
    can_increment: bool,
    disabled: bool,
    on_decrement: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_increment: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    _theme: &Theme,
) -> AnyElement {
    h_flex()
        .items_center()
        .gap_1()
        .when(disabled, |this| this.opacity(0.55))
        .child(
            Button::new(format!("{id_prefix}-dec"))
                .label("−")
                .outline()
                .small()
                .disabled(disabled || !can_decrement)
                .accessibility_label(format!("Decrease {aria_label}"))
                .on_click(on_decrement),
        )
        .child(
            div().w(px(96.)).child(
                Input::new(input)
                    .small()
                    .disabled(disabled)
                    .aria_label(aria_label.clone())
                    .w_full(),
            ),
        )
        .child(
            Button::new(format!("{id_prefix}-inc"))
                .label("+")
                .outline()
                .small()
                .disabled(disabled || !can_increment)
                .accessibility_label(format!("Increase {aria_label}"))
                .on_click(on_increment),
        )
        .into_any_element()
}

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
            // Search results: stack matching section cards inside a scrollable area.
            let cards: Vec<AnyElement> = matching_sections
                .iter()
                .map(|section| self.render_settings_section(*section, &search, cx))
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
                                    workspace.update(cx, |this, cx| {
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
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().gap_4().pb_4().children(cards))
                    .into_any_element()
            }
        } else {
            let accent = cx.theme().blue;
            let list_hover = cx.theme().list_hover;
            let muted = cx.theme().muted;
            let radius = cx.theme().radius;
            let muted_fg = cx.theme().muted_foreground;
            let fg = cx.theme().foreground;
            h_flex()
                .w_full()
                .flex_1()
                .min_h_0()
                .items_start()
                .gap_6()
                .when(narrow, |this| this.flex_col().gap_3())
                .child(
                    v_flex()
                        .w(px(196.))
                        .when(narrow, |this| this.w_full().flex_row().flex_wrap().gap_1())
                        .flex_none()
                        .gap_1()
                        .pt_1()
                        .children(SettingsSection::all().into_iter().map(|section| {
                            let label = ui_text(&ui_language, section.label());
                            let selected = self.settings_section == section;
                            let modified = self.section_is_modified(section);
                            let nav_workspace = workspace.clone();
                            clickable_row(
                                format!("settings-section-{section:?}"),
                                label.clone(),
                                cx.theme(),
                                Some(list_hover),
                                move |_window, cx| {
                                    nav_workspace.update(cx, |this, cx| {
                                        this.settings_section = section;
                                        if this
                                            .settings_feedback
                                            .as_ref()
                                            .is_some_and(|fb| !fb.is_error)
                                        {
                                            this.settings_feedback = None;
                                        }
                                        cx.notify();
                                    });
                                },
                            )
                            .when(!narrow, |row| row.w_full())
                            .justify_between()
                            .gap_2()
                            .px_2p5()
                            .py_1p5()
                            .rounded(radius)
                            .aria_selected(selected)
                            .when(selected, |this| this.bg(muted))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Icon::new(section.icon())
                                            .flex_none()
                                            .small()
                                            .text_color(if selected { accent } else { muted_fg }),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(if selected {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(if selected { fg } else { muted_fg })
                                            .child(label),
                                    ),
                            )
                            .when(modified, |this| {
                                this.child(
                                    div()
                                        .flex_none()
                                        .w(px(6.))
                                        .h(px(6.))
                                        .rounded_full()
                                        .bg(accent),
                                )
                            })
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .when(narrow, |this| this.w_full())
                        .overflow_y_scrollbar()
                        .child(self.render_settings_section(self.settings_section, "", cx)),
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
                                        div().text_sm().text_color(theme.muted_foreground).child(
                                            ui_text(
                                                &ui_language,
                                                "Personalize the interface and workspace.",
                                            ),
                                        ),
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
                        let accent_color = if feedback.is_error {
                            theme.red
                        } else {
                            theme.green
                        };
                        let icon = if feedback.is_error {
                            assets::IconName::CircleAlert
                        } else {
                            assets::IconName::CircleCheck
                        };
                        this.child(
                            h_flex()
                                .id("settings-feedback")
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px_3()
                                .py_2()
                                .rounded(theme.radius)
                                .border_1()
                                .border_color(accent_color.opacity(0.45))
                                .bg(accent_color.opacity(opacity::BADGE_FILL))
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Icon::new(icon)
                                                .flex_none()
                                                .small()
                                                .text_color(accent_color),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_sm()
                                                .child(feedback.message),
                                        ),
                                )
                                .child(
                                    Button::new("dismiss-settings-feedback")
                                        .icon(assets::IconName::X)
                                        .ghost()
                                        .small()
                                        .tooltip(ui_text(&ui_language, "Dismiss"))
                                        .accessibility_label(ui_text(&ui_language, "Dismiss"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings_feedback = None;
                                            cx.notify();
                                        })),
                                ),
                        )
                    })
                    .child(content),
            )
            .into_any_element()
    }

    fn render_settings_section(
        &mut self,
        section: SettingsSection,
        search: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match section {
            SettingsSection::Appearance => self.render_appearance_settings(search, cx),
            SettingsSection::Interface => self.render_interface_settings(search, cx),
            SettingsSection::Editor => self.render_editor_settings(search, cx),
            SettingsSection::Requests => self.render_request_settings(search, cx),
            SettingsSection::Advanced => self.render_advanced_settings(search, cx),
        }
    }

    /// Section header row: title, subtitle and a restore-defaults action
    /// (disabled when already at defaults).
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
        let modified = self.section_is_modified(section);
        let show_restore = section != SettingsSection::Advanced;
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
            .when(show_restore, |this| {
                this.child(
                    Button::new(format!("settings-restore-{section:?}"))
                        .label(ui_text(ui_language, "Restore defaults"))
                        .ghost()
                        .small()
                        .disabled(!modified)
                        .tooltip(ui_text(
                            ui_language,
                            if modified {
                                "Restore section defaults"
                            } else {
                                "Already using defaults"
                            },
                        ))
                        .accessibility_label(ui_text(ui_language, "Restore section defaults"))
                        .on_click(move |_, window, cx| {
                            workspace.update(cx, |this, cx| {
                                this.restore_settings_defaults(section, window, cx);
                            });
                        }),
                )
            })
            .into_any_element()
    }

    /// Reusable live tree-sitter editor preview shared by Appearance and Editor.
    fn render_live_editor_preview(&self, theme: &Theme, ui_language: &str, cx: &App) -> AnyElement {
        let font_size = self.settings.editor_font_size as f32;
        let line_height = font_size * self.settings.editor_line_spacing_percent as f32 / 100.;
        let preview_height = (line_height * 8.0 + 20.0).clamp(150., 280.);
        let editor_preset = ThemePreset::from_id(&self.settings.editor_theme_preset);
        v_flex()
            .w_full()
            .gap_1()
            .pt_1()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted_foreground)
                    .child(ui_text(ui_language, "Live preview")),
            )
            .child(
                div()
                    .w_full()
                    .h(px(preview_height))
                    .rounded(theme.radius)
                    .overflow_hidden()
                    .border_1()
                    .border_color(theme.border)
                    .child(super::editor_pane::ThemedEditor::new(
                        Editor::new(&self.settings_preview_editor)
                            .bordered(false)
                            .readonly(true)
                            .text_size(px(font_size))
                            .line_height(px(line_height))
                            .aria_label(ui_text(ui_language, "Editor live preview"))
                            .size_full(),
                        editor_preset,
                        false,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_appearance_settings(&mut self, search: &str, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let workspace = cx.entity();
        let theme = cx.theme();
        let current_preset =
            ThemePreset::from_id(&self.settings.theme_preset).unwrap_or(ThemePreset::VscodeDark);
        let filter = self
            .settings_theme_filter
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let show_all = self.settings_theme_show_all;
        let mode_filter = self.settings_theme_mode_filter;

        let show_interface_theme = setting_matches(
            search,
            &ui_language,
            "Interface theme",
            "Choose the interface theme and code editor theme.",
            "theme appearance color colors dark light preset",
        );
        let show_editor_theme = setting_matches(
            search,
            &ui_language,
            "Editor theme",
            "Theme used by code editors only",
            "editor theme syntax highlight code color",
        );
        let show_all_rows = !show_interface_theme && !show_editor_theme;

        let total_themes = ThemePreset::all().len();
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
            if !show_all && filter.is_empty() && presets.len() > THEME_PREVIEW_LIMIT {
                // Keep the selected preset visible even if it falls past the limit.
                let selected_index = presets.iter().position(|preset| *preset == current_preset);
                presets.truncate(THEME_PREVIEW_LIMIT);
                if let Some(ix) = selected_index
                    && ix >= THEME_PREVIEW_LIMIT
                {
                    presets[THEME_PREVIEW_LIMIT - 1] = current_preset;
                }
            }
            v_flex()
                .w_full()
                .gap_2()
                .child(micro_label(
                    format!(
                        "{} · {total}",
                        ui_text(
                            &ui_language,
                            if dark { "Dark themes" } else { "Light themes" },
                        )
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

        let show_dark = mode_filter != Some(false);
        let show_light = mode_filter != Some(true);
        let dark_themes = show_dark.then(|| theme_group(true, &workspace));
        let light_themes = show_light.then(|| theme_group(false, &workspace));
        let editor_theme_control = self.editor_theme_control(&workspace);
        let editor_theme_preview = self.render_live_editor_preview(theme, &ui_language, cx);
        let interface_theme = current_preset.label().to_string();
        let editor_theme_label = ThemePreset::from_id(&self.settings.editor_theme_preset)
            .map(|preset| preset.label().to_string())
            .unwrap_or_else(|| ui_text(&ui_language, "Follows interface theme"));

        let mut card = panel_card(theme)
            .w_full()
            .gap_3()
            .p_4()
            .child(self.settings_card_header(
                theme,
                SettingsSection::Appearance,
                "Appearance",
                "Choose the interface theme and code editor theme.",
                &workspace,
            ));

        if show_interface_theme || show_all_rows {
            card = card
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(div().text_xs().text_color(theme.muted_foreground).child(
                            ui_text_with(
                                &ui_language,
                                "Interface theme · {theme}",
                                &[("{theme}", &interface_theme)],
                            ),
                        ))
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    Button::new("theme-mode-all")
                                        .label(ui_text(&ui_language, "All"))
                                        .ghost()
                                        .small()
                                        .selected(mode_filter.is_none())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings_theme_mode_filter = None;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("theme-mode-dark")
                                        .label(ui_text(&ui_language, "Dark"))
                                        .ghost()
                                        .small()
                                        .selected(mode_filter == Some(true))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings_theme_mode_filter = Some(true);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("theme-mode-light")
                                        .label(ui_text(&ui_language, "Light"))
                                        .ghost()
                                        .small()
                                        .selected(mode_filter == Some(false))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings_theme_mode_filter = Some(false);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Input::new(&self.settings_theme_filter)
                                        .small()
                                        .aria_label(ui_text(&ui_language, "Filter themes"))
                                        .w(px(170.)),
                                )
                                .child(
                                    Button::new("settings-toggle-all-themes")
                                        .label(if show_all {
                                            ui_text(&ui_language, "Show fewer")
                                        } else {
                                            format!(
                                                "{} ({total_themes})",
                                                ui_text(&ui_language, "Show all")
                                            )
                                        })
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings_theme_show_all =
                                                !this.settings_theme_show_all;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .when_some(dark_themes, |this, group| this.child(group))
                .when_some(light_themes, |this, group| this.child(group));
        }

        if show_editor_theme || show_all_rows {
            if show_interface_theme || show_all_rows {
                card = card.child(div().w_full().h(px(1.)).bg(theme.border));
            }
            card = card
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
                .child(editor_theme_preview);
        }

        card.into_any_element()
    }

    fn render_interface_settings(&mut self, search: &str, cx: &mut Context<Self>) -> AnyElement {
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
        let follow_cursor = self.settings.follow_cursor;
        let compact_rows = self.settings.compact_rows;
        let window_controls_position = self.settings.window_controls_position;
        let tab_close_position = self.settings.tab_close_button_position;
        let system_controls_side = match self.window_controls_layout.position {
            WindowControlsPosition::Left => ui_text(&ui_language, "Left"),
            WindowControlsPosition::Right => ui_text(&ui_language, "Right"),
        };
        let effective_controls =
            resolve_window_controls_layout(window_controls_position, &self.window_controls_layout);
        let resolved_side = match effective_controls.position {
            WindowControlsPosition::Left => ui_text(&ui_language, "Left"),
            WindowControlsPosition::Right => ui_text(&ui_language, "Right"),
        };
        let preview_workspace = workspace.clone();
        let follow_workspace = workspace.clone();
        let density_workspace = workspace.clone();
        let window_controls_workspace = workspace.clone();
        let tab_close_workspace = workspace.clone();
        let theme = cx.theme();

        let show_lang = setting_matches(
            search,
            &ui_language,
            "Interface language",
            "Choose the language used by the interface",
            "language locale i18n translation",
        );
        let show_window_controls_row = setting_matches(
            search,
            &ui_language,
            "Window controls",
            "Choose which side of the title bar shows the window buttons.",
            "window controls buttons minimize maximize close title bar left right system auto position",
        );
        let show_tab_close_row = setting_matches(
            search,
            &ui_language,
            "Tab close button",
            "Choose which side of each tab shows the close button.",
            "tab close button left right system auto position",
        );
        let show_preview_row = setting_matches(
            search,
            &ui_language,
            "Show preview pane",
            "Open the documentation preview beside the editor.",
            "preview split pane layout",
        );
        let show_follow_row = setting_matches(
            search,
            &ui_language,
            "Follow editor cursor",
            "Sync the preview pane to the operation or schema under the cursor by default.",
            "follow cursor sync scroll preview",
        );
        let show_density_row = setting_matches(
            search,
            &ui_language,
            "Compact rows",
            "Tighter row heights in endpoint lists, request tables and response headers.",
            "density compact spacing table list row height",
        );
        let show_all_rows = !show_lang
            && !show_window_controls_row
            && !show_tab_close_row
            && !show_preview_row
            && !show_follow_row
            && !show_density_row;

        let mut card = panel_card(theme)
            .w_full()
            .gap_3()
            .p_4()
            .child(self.settings_card_header(
                theme,
                SettingsSection::Interface,
                "Interface",
                "Language and workspace layout.",
                &workspace,
            ));

        if show_lang || show_all_rows {
            card = card.child(settings_row(
                theme,
                ui_text(&ui_language, "Interface language"),
                Some(ui_text_with(
                    &ui_language,
                    "Choose the language used by the interface · {language}",
                    &[("{language}", &language_label)],
                )),
                language_control,
            ));
        }

        if show_window_controls_row
            || show_tab_close_row
            || show_preview_row
            || show_follow_row
            || show_density_row
            || show_all_rows
        {
            if show_lang || show_all_rows {
                card = card.child(div().w_full().h(px(1.)).bg(theme.border));
            }
            if show_window_controls_row || show_all_rows {
                let description = if window_controls_position == TabCloseButtonPosition::Auto {
                    ui_text_with(
                        &ui_language,
                        "Follows system window controls · {side}",
                        &[("{side}", &system_controls_side)],
                    )
                } else {
                    ui_text(
                        &ui_language,
                        "Choose which side of the title bar shows the window buttons.",
                    )
                };
                let window_controls_control = h_flex().items_center().gap_1().children(
                    [
                        (
                            "settings-window-controls-auto",
                            TabCloseButtonPosition::Auto,
                            ui_text(&ui_language, "System"),
                        ),
                        (
                            "settings-window-controls-left",
                            TabCloseButtonPosition::Left,
                            ui_text(&ui_language, "Left"),
                        ),
                        (
                            "settings-window-controls-right",
                            TabCloseButtonPosition::Right,
                            ui_text(&ui_language, "Right"),
                        ),
                    ]
                    .into_iter()
                    .map(|(id, position, label)| {
                        let selected = window_controls_position == position;
                        let ws = window_controls_workspace.clone();
                        let button = Button::new(id)
                            .label(label.clone())
                            .small()
                            .selected(selected)
                            .aria_selected(selected)
                            .accessibility_label(format!(
                                "{}: {label}",
                                ui_text(&ui_language, "Window controls")
                            ))
                            .on_click(move |_, _, cx| {
                                ws.update(cx, |this, cx| {
                                    this.on_set_window_controls_position(position, cx);
                                });
                            });
                        if selected {
                            button.primary()
                        } else {
                            button.outline()
                        }
                    }),
                );
                card = card.child(settings_row(
                    theme,
                    ui_text(&ui_language, "Window controls"),
                    Some(description),
                    window_controls_control,
                ));
            }
            if show_tab_close_row || show_all_rows {
                let description = if tab_close_position == TabCloseButtonPosition::Auto {
                    ui_text_with(
                        &ui_language,
                        "Follows system window controls · {side}",
                        &[("{side}", &resolved_side)],
                    )
                } else {
                    ui_text(
                        &ui_language,
                        "Choose which side of each tab shows the close button.",
                    )
                };
                let tab_close_control = h_flex().items_center().gap_1().children(
                    [
                        (
                            "settings-tab-close-auto",
                            TabCloseButtonPosition::Auto,
                            ui_text(&ui_language, "System"),
                        ),
                        (
                            "settings-tab-close-left",
                            TabCloseButtonPosition::Left,
                            ui_text(&ui_language, "Left"),
                        ),
                        (
                            "settings-tab-close-right",
                            TabCloseButtonPosition::Right,
                            ui_text(&ui_language, "Right"),
                        ),
                    ]
                    .into_iter()
                    .map(|(id, position, label)| {
                        let selected = tab_close_position == position;
                        let ws = tab_close_workspace.clone();
                        let button = Button::new(id)
                            .label(label.clone())
                            .small()
                            .selected(selected)
                            .aria_selected(selected)
                            .accessibility_label(format!(
                                "{}: {label}",
                                ui_text(&ui_language, "Tab close button")
                            ))
                            .on_click(move |_, _, cx| {
                                ws.update(cx, |this, cx| {
                                    this.on_set_tab_close_button_position(position, cx);
                                });
                            });
                        if selected {
                            button.primary()
                        } else {
                            button.outline()
                        }
                    }),
                );
                card = card.child(settings_row(
                    theme,
                    ui_text(&ui_language, "Tab close button"),
                    Some(description),
                    tab_close_control,
                ));
            }
            if show_preview_row || show_all_rows {
                card = card.child(settings_row(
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
                            preview_workspace.update(cx, |this, cx| {
                                this.on_toggle_preview(&TogglePreview, window, cx);
                            });
                        }),
                ));
            }
            if show_follow_row || show_all_rows {
                card = card.child(settings_row(
                    theme,
                    ui_text(&ui_language, "Follow editor cursor"),
                    Some(ui_text(
                        &ui_language,
                        "Sync the preview pane to the operation or schema under the cursor by default.",
                    )),
                    Switch::new("settings-toggle-follow-cursor")
                        .checked(follow_cursor)
                        .accessibility_label(ui_text(&ui_language, "Follow editor cursor"))
                        .on_change(move |_, _, cx| {
                            follow_workspace.update(cx, |this, cx| {
                                this.on_toggle_follow_cursor(cx);
                            });
                        }),
                ));
            }
            if show_density_row || show_all_rows {
                card = card.child(settings_row(
                    theme,
                    ui_text(&ui_language, "Compact rows"),
                    Some(ui_text(
                        &ui_language,
                        "Tighter row heights in endpoint lists, request tables and response headers.",
                    )),
                    Switch::new("settings-toggle-compact-rows")
                        .checked(compact_rows)
                        .accessibility_label(ui_text(&ui_language, "Compact rows"))
                        .on_change(move |_, _, cx| {
                            density_workspace.update(cx, |this, cx| {
                                this.on_toggle_compact_rows(cx);
                            });
                        }),
                ));
            }
        }

        card.into_any_element()
    }

    fn render_editor_settings(&mut self, search: &str, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let vim_mode = self.settings.vim_mode;
        let vim_owns_ctrl = self.settings.vim_owns_ctrl_keys;
        let vim_timeout_ms = self.settings.vim_timeout_ms;
        let show_line_numbers = self.settings.show_line_numbers;
        let word_wrap = self.settings.word_wrap;
        let indent_size = self.settings.indent_size;
        let font_size = self.settings.editor_font_size;
        let line_spacing = self.settings.editor_line_spacing_percent;

        let workspace = cx.entity();
        let theme = cx.theme();

        let show_line_num_row = setting_matches(
            search,
            &ui_language,
            "Show line numbers",
            "Show line numbers in document and request-body editors.",
            "gutter line numbers",
        );
        let show_wrap_row = setting_matches(
            search,
            &ui_language,
            "Word wrap",
            "Wrap long lines inside code editors instead of scrolling horizontally.",
            "soft wrap word wrap lines",
        );
        let show_indent_row = setting_matches(
            search,
            &ui_language,
            "Indent size",
            "Spaces per indentation level for editing and formatting.",
            "indent tab size spaces 2 4 formatting",
        );
        let show_vim_block = setting_matches(
            search,
            &ui_language,
            "Vim mode",
            "Use Vim-style normal and insert modes in the editor.",
            "vim ctrl keys ambiguous mapping timeout modal",
        );
        let show_typo_block = setting_matches(
            search,
            &ui_language,
            "Typography",
            "Editor font size and line spacing",
            "font size line spacing height typography px",
        );
        let show_all_rows = !show_line_num_row
            && !show_wrap_row
            && !show_indent_row
            && !show_vim_block
            && !show_typo_block;

        let mut card = panel_card(theme)
            .w_full()
            .gap_3()
            .p_4()
            .child(self.settings_card_header(
                theme,
                SettingsSection::Editor,
                "Editor",
                "Display options, Vim behavior and typography.",
                &workspace,
            ));

        let has_display_rows =
            show_line_num_row || show_wrap_row || show_indent_row || show_all_rows;
        if show_line_num_row || show_all_rows {
            let ws = workspace.clone();
            card = card.child(settings_row(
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
                        ws.update(cx, |this, cx| {
                            this.on_toggle_line_numbers(window, cx);
                        });
                    }),
            ));
        }
        if show_wrap_row || show_all_rows {
            let ws = workspace.clone();
            card = card.child(settings_row(
                theme,
                ui_text(&ui_language, "Word wrap"),
                Some(ui_text(
                    &ui_language,
                    "Wrap long lines inside code editors instead of scrolling horizontally.",
                )),
                Switch::new("settings-toggle-word-wrap")
                    .checked(word_wrap)
                    .accessibility_label(ui_text(&ui_language, "Word wrap"))
                    .on_change(move |_, window, cx| {
                        ws.update(cx, |this, cx| {
                            this.on_toggle_word_wrap(window, cx);
                        });
                    }),
            ));
        }
        if show_indent_row || show_all_rows {
            let ws_2 = workspace.clone();
            let ws_4 = workspace.clone();
            card = card.child(settings_row(
                theme,
                ui_text(&ui_language, "Indent size"),
                Some(ui_text(
                    &ui_language,
                    "Spaces per indentation level for editing and formatting.",
                )),
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("settings-indent-2")
                            .label(ui_text(&ui_language, "2 spaces"))
                            .outline()
                            .small()
                            .selected(indent_size == 2)
                            .aria_selected(indent_size == 2)
                            .on_click(move |_, _, cx| {
                                ws_2.update(cx, |this, cx| {
                                    this.on_set_indent_size(2, cx);
                                });
                            }),
                    )
                    .child(
                        Button::new("settings-indent-4")
                            .label(ui_text(&ui_language, "4 spaces"))
                            .outline()
                            .small()
                            .selected(indent_size == 4)
                            .aria_selected(indent_size == 4)
                            .on_click(move |_, _, cx| {
                                ws_4.update(cx, |this, cx| {
                                    this.on_set_indent_size(4, cx);
                                });
                            }),
                    ),
            ));
        }

        if show_vim_block || show_all_rows {
            if has_display_rows {
                card = card.child(div().w_full().h(px(1.)).bg(theme.border));
            }
            let vim_ws = workspace.clone();
            let ctrl_ws = workspace.clone();
            let vim_dec_ws = workspace.clone();
            let vim_inc_ws = workspace.clone();
            card = card
                .child(micro_label(ui_text(&ui_language, "Vim"), theme.muted_foreground))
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
                            vim_ws.update(cx, |this, cx| {
                                this.on_toggle_vim_mode(window, cx);
                            });
                        }),
                ))
                .child(
                    settings_row(
                        theme,
                        ui_text(&ui_language, "Vim owns Ctrl keys"),
                        Some(ui_text(
                            &ui_language,
                            "In insert mode, Ctrl chords like Ctrl-w and Ctrl-r reach Vim; clipboard and undo chords stay with the editor.",
                        )),
                        Switch::new("settings-toggle-vim-ctrl")
                            .checked(vim_owns_ctrl)
                            .disabled(!vim_mode)
                            .accessibility_label(ui_text(&ui_language, "Vim owns Ctrl keys"))
                            .on_change(move |_, _, cx| {
                                ctrl_ws.update(cx, |this, cx| {
                                    this.on_toggle_vim_ctrl_keys(cx);
                                });
                            }),
                    )
                    .when(!vim_mode, |this| this.opacity(0.55)),
                )
                .child(
                    settings_row(
                        theme,
                        ui_text(&ui_language, "Ambiguous mapping timeout"),
                        Some(ui_text(
                            &ui_language,
                            "How long Vim waits for the rest of a mapping (100–5000 ms).",
                        )),
                        numeric_stepper(
                            "vim-timeout",
                            &self.vim_timeout_input,
                            ui_text(&ui_language, "Ambiguous mapping timeout"),
                            format!("{vim_timeout_ms} ms"),
                            vim_timeout_ms > 100,
                            vim_timeout_ms < 5000,
                            !vim_mode,
                            move |_, window, cx| {
                                vim_dec_ws.update(cx, |this, cx| {
                                    let next = this.settings.vim_timeout_ms.saturating_sub(100);
                                    this.set_vim_timeout(next, window, cx);
                                });
                            },
                            move |_, window, cx| {
                                vim_inc_ws.update(cx, |this, cx| {
                                    let next = this.settings.vim_timeout_ms.saturating_add(100);
                                    this.set_vim_timeout(next, window, cx);
                                });
                            },
                            theme,
                        ),
                    )
                    .when(!vim_mode, |this| this.opacity(0.55)),
                );
        }

        if show_typo_block || show_all_rows {
            if has_display_rows || show_vim_block || show_all_rows {
                card = card.child(div().w_full().h(px(1.)).bg(theme.border));
            }
            let font_dec_ws = workspace.clone();
            let font_inc_ws = workspace.clone();
            let spacing_dec_ws = workspace.clone();
            let spacing_inc_ws = workspace.clone();
            let live_preview = self.render_live_editor_preview(theme, &ui_language, cx);
            card = card.child(
                v_flex()
                    .w_full()
                    .gap_3()
                    .child(micro_label(
                        ui_text(&ui_language, "Typography"),
                        theme.muted_foreground,
                    ))
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .child(settings_row(
                                theme,
                                ui_text(&ui_language, "Editor font size"),
                                Some(ui_text(
                                    &ui_language,
                                    "Font size in pixels (10–24).",
                                )),
                                numeric_stepper(
                                    "editor-font-size",
                                    &self.editor_font_size_input,
                                    ui_text(&ui_language, "Editor font size"),
                                    format!("{font_size} px"),
                                    font_size > EDITOR_FONT_SIZE_MIN,
                                    font_size < EDITOR_FONT_SIZE_MAX,
                                    false,
                                    move |_, window, cx| {
                                        font_dec_ws.update(cx, |this, cx| {
                                            this.set_editor_font_size(
                                                this.settings.editor_font_size.saturating_sub(1),
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                    move |_, window, cx| {
                                        font_inc_ws.update(cx, |this, cx| {
                                            this.set_editor_font_size(
                                                this.settings.editor_font_size.saturating_add(1),
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                    theme,
                                ),
                            ))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .children(EDITOR_FONT_SIZE_PRESETS.into_iter().map(|preset| {
                                        let ws = workspace.clone();
                                        Button::new(format!("font-preset-{preset}"))
                                            .label(format!("{preset} px"))
                                            .ghost()
                                            .small()
                                            .selected(font_size == preset)
                                            .on_click(move |_, window, cx| {
                                                ws.update(cx, |this, cx| {
                                                    this.set_editor_font_size(preset, window, cx);
                                                });
                                            })
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .child(settings_row(
                                theme,
                                ui_text(&ui_language, "Line spacing"),
                                Some(ui_text(
                                    &ui_language,
                                    "Line height as a percentage of the font size (100–200).",
                                )),
                                numeric_stepper(
                                    "editor-line-spacing",
                                    &self.editor_line_spacing_input,
                                    ui_text(&ui_language, "Line spacing"),
                                    format!("{line_spacing}%"),
                                    line_spacing > EDITOR_LINE_SPACING_MIN,
                                    line_spacing < EDITOR_LINE_SPACING_MAX,
                                    false,
                                    move |_, window, cx| {
                                        spacing_dec_ws.update(cx, |this, cx| {
                                            this.set_editor_line_spacing(
                                                this.settings
                                                    .editor_line_spacing_percent
                                                    .saturating_sub(10),
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                    move |_, window, cx| {
                                        spacing_inc_ws.update(cx, |this, cx| {
                                            this.set_editor_line_spacing(
                                                this.settings
                                                    .editor_line_spacing_percent
                                                    .saturating_add(10),
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                    theme,
                                ),
                            ))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .children([120u8, 150, 175].into_iter().map(|preset| {
                                        let ws = workspace.clone();
                                        Button::new(format!("spacing-preset-{preset}"))
                                            .label(format!("{preset}%"))
                                            .ghost()
                                            .small()
                                            .selected(line_spacing == preset)
                                            .on_click(move |_, window, cx| {
                                                ws.update(cx, |this, cx| {
                                                    this.set_editor_line_spacing(
                                                        preset, window, cx,
                                                    );
                                                });
                                            })
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .child(settings_row(
                                theme,
                                ui_text(&ui_language, "Interface font"),
                                Some(ui_text(
                                    &ui_language,
                                    "Font family for menus, panels and labels. Leave empty to use the theme default.",
                                )),
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div().w(px(220.)).child(
                                            Input::new(&self.ui_font_family_input)
                                                .small()
                                                .aria_label(ui_text(
                                                    &ui_language,
                                                    "Interface font",
                                                )),
                                        ),
                                    )
                                    .child(
                                        Button::new("reset-ui-font")
                                            .icon(assets::IconName::RotateCcw)
                                            .ghost()
                                            .small()
                                            .tooltip(ui_text(&ui_language, "Use the theme default"))
                                            .accessibility_label(ui_text(
                                                &ui_language,
                                                "Reset interface font",
                                            ))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.reset_font_family(true, window, cx);
                                            })),
                                    ),
                            ))
                            .child(settings_row(
                                theme,
                                ui_text(&ui_language, "Code font"),
                                Some(ui_text(
                                    &ui_language,
                                    "Font family for editors, code blocks and request bodies. Leave empty to use the theme default.",
                                )),
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div().w(px(220.)).child(
                                            Input::new(&self.editor_font_family_input)
                                                .small()
                                                .aria_label(ui_text(&ui_language, "Code font")),
                                        ),
                                    )
                                    .child(
                                        Button::new("reset-editor-font")
                                            .icon(assets::IconName::RotateCcw)
                                            .ghost()
                                            .small()
                                            .tooltip(ui_text(&ui_language, "Use the theme default"))
                                            .accessibility_label(ui_text(
                                                &ui_language,
                                                "Reset code font",
                                            ))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.reset_font_family(false, window, cx);
                                            })),
                                    ),
                            )),
                    )
                    .child(live_preview),
            );
        }

        card.into_any_element()
    }

    fn render_request_settings(&mut self, search: &str, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let workspace = cx.entity();
        let validation_limit_mb = self.settings.validation_limit_mb;
        let timeout_seconds = self.settings.request_timeout_seconds;
        let theme = cx.theme();

        let show_limit = setting_matches(
            search,
            &ui_language,
            "Validation size limit",
            "Larger documents skip automatic validation. Choose 1–100 MiB.",
            "validation size limit mib large spec",
        );
        let show_timeout = setting_matches(
            search,
            &ui_language,
            "Request timeout",
            "Maximum time to wait for an API response. Choose 1–300 seconds.",
            "http request timeout seconds network",
        );
        let follow_redirects = self.settings.follow_redirects;
        let allow_insecure_localhost_tls = self.settings.allow_insecure_localhost_tls;
        let show_redirects = setting_matches(
            search,
            &ui_language,
            "Follow HTTP redirects",
            "Automatically follow 3xx redirect responses when sending API requests.",
            "redirect http 301 302 follow",
        );
        let show_localhost_tls = setting_matches(
            search,
            &ui_language,
            "Allow self-signed TLS on localhost",
            "Skip TLS certificate verification only for https://localhost and 127.0.0.1.",
            "tls ssl certificate self-signed localhost https insecure",
        );
        let show_proto_includes = setting_matches(
            search,
            &ui_language,
            "Proto include paths",
            "Extra directories used to resolve imports in .proto files.",
            "grpc protobuf proto import include directory path",
        );
        let show_all_rows = !show_limit
            && !show_timeout
            && !show_redirects
            && !show_localhost_tls
            && !show_proto_includes;

        let mut card = panel_card(theme)
            .w_full()
            .gap_3()
            .p_4()
            .child(self.settings_card_header(
                theme,
                SettingsSection::Requests,
                "Request behavior",
                "Validation and timeout defaults for API requests.",
                &workspace,
            ));

        if show_limit || show_all_rows {
            let dec_ws = workspace.clone();
            let inc_ws = workspace.clone();
            card = card.child(settings_row(
                theme,
                ui_text(&ui_language, "Validation size limit"),
                Some(ui_text(
                    &ui_language,
                    "Larger documents skip automatic validation (1–100 MiB).",
                )),
                numeric_stepper(
                    "validation-limit",
                    &self.validation_limit_input,
                    ui_text(&ui_language, "Validation size limit"),
                    format!("{validation_limit_mb} MiB"),
                    validation_limit_mb > 1,
                    validation_limit_mb < 100,
                    false,
                    move |_, window, cx| {
                        dec_ws.update(cx, |this, cx| {
                            let step = if this.settings.validation_limit_mb <= 5 {
                                1
                            } else {
                                5
                            };
                            this.set_validation_limit(
                                this.settings.validation_limit_mb.saturating_sub(step),
                                window,
                                cx,
                            );
                        });
                    },
                    move |_, window, cx| {
                        inc_ws.update(cx, |this, cx| {
                            let step = if this.settings.validation_limit_mb < 5 {
                                1
                            } else {
                                5
                            };
                            this.set_validation_limit(
                                this.settings.validation_limit_mb.saturating_add(step),
                                window,
                                cx,
                            );
                        });
                    },
                    theme,
                ),
            ));
        }

        if show_timeout || show_all_rows {
            let dec_ws = workspace.clone();
            let inc_ws = workspace.clone();
            card = card.child(settings_row(
                theme,
                ui_text(&ui_language, "Request timeout"),
                Some(ui_text(
                    &ui_language,
                    "Maximum time to wait for an API response (1–300 seconds).",
                )),
                numeric_stepper(
                    "request-timeout",
                    &self.timeout_input,
                    ui_text(&ui_language, "Request timeout"),
                    format!("{timeout_seconds} s"),
                    timeout_seconds > 1,
                    timeout_seconds < 300,
                    false,
                    move |_, window, cx| {
                        dec_ws.update(cx, |this, cx| {
                            let step = if this.settings.request_timeout_seconds <= 5 {
                                1
                            } else {
                                5
                            };
                            this.set_request_timeout(
                                this.settings.request_timeout_seconds.saturating_sub(step),
                                window,
                                cx,
                            );
                        });
                    },
                    move |_, window, cx| {
                        inc_ws.update(cx, |this, cx| {
                            let step = if this.settings.request_timeout_seconds < 5 {
                                1
                            } else {
                                5
                            };
                            this.set_request_timeout(
                                this.settings.request_timeout_seconds.saturating_add(step),
                                window,
                                cx,
                            );
                        });
                    },
                    theme,
                ),
            ));
        }

        if show_proto_includes || show_all_rows {
            card = card.child(settings_row(
                theme,
                ui_text(&ui_language, "Proto include paths"),
                Some(ui_text(
                    &ui_language,
                    "Extra directories for resolving imports in .proto files. Separate with commas; press Enter to apply.",
                )),
                div().w(px(320.)).child(
                    Input::new(&self.proto_include_input)
                        .small()
                        .aria_label(ui_text(&ui_language, "Proto include paths")),
                ),
            ));
        }

        if show_redirects || show_all_rows {
            let toggle_ws = workspace.clone();
            card = card.child(settings_row(
                theme,
                ui_text(&ui_language, "Follow HTTP redirects"),
                Some(ui_text(
                    &ui_language,
                    "Automatically follow 3xx redirect responses when sending API requests.",
                )),
                Switch::new("settings-follow-redirects")
                    .checked(follow_redirects)
                    .accessibility_label(ui_text(&ui_language, "Follow HTTP redirects"))
                    .on_change(move |checked, _, cx| {
                        toggle_ws.update(cx, |this, cx| {
                            this.set_follow_redirects(*checked, cx);
                        });
                    }),
            ));
        }

        if show_localhost_tls || show_all_rows {
            let toggle_ws = workspace.clone();
            card = card.child(settings_row(
                theme,
                ui_text(&ui_language, "Allow self-signed TLS on localhost"),
                Some(ui_text(
                    &ui_language,
                    "Skip TLS certificate verification only for https://localhost and 127.0.0.1.",
                )),
                Switch::new("settings-insecure-localhost-tls")
                    .checked(allow_insecure_localhost_tls)
                    .accessibility_label(ui_text(
                        &ui_language,
                        "Allow self-signed TLS on localhost",
                    ))
                    .on_change(move |checked, _, cx| {
                        toggle_ws.update(cx, |this, cx| {
                            this.set_allow_insecure_localhost_tls(*checked, cx);
                        });
                    }),
            ));
        }

        card.into_any_element()
    }

    fn render_advanced_settings(&mut self, search: &str, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let workspace = cx.entity();
        let theme = cx.theme();
        let settings_file_path = settings_path();
        let settings_path_display = settings_file_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| ui_text(&ui_language, "Unknown"));
        let vimrc_file_path =
            directories::UserDirs::new().map(|dirs| dirs.home_dir().join(".vimcorerc"));
        let vimrc_path_display = vimrc_file_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "~/.vimcorerc".to_string());
        let recent_count = self.settings.recent_files.len();
        let history_count = self.request_history.len();

        let show_files = setting_matches(
            search,
            &ui_language,
            "Settings file",
            "Config file locations and diagnostics.",
            "settings.json vimrc vimcorerc config path open",
        );
        let show_privacy = setting_matches(
            search,
            &ui_language,
            "Data & privacy",
            "Clear recent files and request history.",
            "recent files request history clear privacy data",
        );
        let show_reset = setting_matches(
            search,
            &ui_language,
            "Restore all settings",
            "Restoring a section resets its settings to their defaults.",
            "reset defaults restore all",
        );
        let show_all_rows = !show_files && !show_privacy && !show_reset;

        let mut card = panel_card(theme)
            .w_full()
            .gap_3()
            .p_4()
            .child(self.settings_card_header(
                theme,
                SettingsSection::Advanced,
                "Advanced",
                "Config file locations, data, and reset controls.",
                &workspace,
            ));

        if show_files || show_all_rows {
            card = card
                .child(settings_row(
                    theme,
                    ui_text(&ui_language, "Settings file"),
                    Some(settings_path_display.clone()),
                    h_flex()
                        .items_center()
                        .gap_1()
                        .when_some(settings_file_path.clone(), |this, path| {
                            let open_ws = workspace.clone();
                            this.child(
                                Button::new("settings-open-file")
                                    .label(ui_text(&ui_language, "Open"))
                                    .ghost()
                                    .small()
                                    .on_click(move |_, window, cx| {
                                        open_ws.update(cx, |this, cx| {
                                            this.open_config_file(path.clone(), window, cx);
                                        });
                                    }),
                            )
                        })
                        .child(
                            Button::new("settings-copy-path")
                                .label(ui_text(&ui_language, "Copy path"))
                                .ghost()
                                .small()
                                .on_click({
                                    let settings_path_display = settings_path_display.clone();
                                    move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            settings_path_display.clone(),
                                        ));
                                    }
                                }),
                        ),
                ))
                .child(settings_row(
                    theme,
                    ui_text(&ui_language, "Vim configuration"),
                    Some(format!(
                        "{vimrc_path_display} · {}",
                        ui_text(&ui_language, "Reloaded when the file changes")
                    )),
                    h_flex()
                        .items_center()
                        .gap_1()
                        .when_some(vimrc_file_path.clone(), |this, path| {
                            let open_ws = workspace.clone();
                            this.child(
                                Button::new("vimrc-open-file")
                                    .label(ui_text(&ui_language, "Open"))
                                    .ghost()
                                    .small()
                                    .on_click(move |_, window, cx| {
                                        open_ws.update(cx, |this, cx| {
                                            this.open_config_file(path.clone(), window, cx);
                                        });
                                    }),
                            )
                        })
                        .child(
                            Button::new("vimrc-copy-path")
                                .label(ui_text(&ui_language, "Copy path"))
                                .ghost()
                                .small()
                                .on_click({
                                    let vimrc_path_display = vimrc_path_display.clone();
                                    move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            vimrc_path_display.clone(),
                                        ));
                                    }
                                }),
                        ),
                ));
        }

        if show_privacy || show_all_rows {
            if show_files || show_all_rows {
                card = card.child(div().w_full().h(px(1.)).bg(theme.border));
            }
            let recent_ws = workspace.clone();
            let history_ws = workspace.clone();
            card = card
                .child(micro_label(
                    ui_text(&ui_language, "Data & privacy"),
                    theme.muted_foreground,
                ))
                .child(settings_row(
                    theme,
                    ui_text(&ui_language, "Recent documents"),
                    Some(ui_text_with(
                        &ui_language,
                        "{count} saved entries",
                        &[("{count}", &recent_count.to_string())],
                    )),
                    Button::new("settings-clear-recent")
                        .label(ui_text(&ui_language, "Clear"))
                        .outline()
                        .small()
                        .disabled(recent_count == 0)
                        .on_click(move |_, _, cx| {
                            recent_ws.update(cx, |this, cx| {
                                this.clear_recent_files(cx);
                            });
                        }),
                ))
                .child(settings_row(
                    theme,
                    ui_text(&ui_language, "Request history"),
                    Some(ui_text_with(
                        &ui_language,
                        "{count} saved entries",
                        &[("{count}", &history_count.to_string())],
                    )),
                    Button::new("settings-clear-history")
                        .label(ui_text(&ui_language, "Clear"))
                        .outline()
                        .small()
                        .disabled(history_count == 0)
                        .on_click(move |_, _, cx| {
                            history_ws.update(cx, |this, cx| {
                                this.clear_request_history(cx);
                            });
                        }),
                ));
        }

        if show_reset || show_all_rows {
            if show_files || show_privacy || show_all_rows {
                card = card.child(div().w_full().h(px(1.)).bg(theme.border));
            }
            let reset_ws = workspace.clone();
            card = card.child(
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
                                "Reset every section back to its original defaults.",
                            )),
                    )
                    .child(
                        Button::new("settings-restore-all")
                            .label(ui_text(&ui_language, "Restore all settings"))
                            .danger()
                            .small()
                            .on_click(move |_, window, cx| {
                                reset_ws.update(cx, |this, cx| {
                                    this.confirm_restore_all_settings(window, cx);
                                });
                            }),
                    ),
            );
        }

        card.into_any_element()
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
                let mut menu =
                    menu.accessibility_label(ui_text(&ui_language, "Interface language"));
                for language in crate::i18n::selectable_languages() {
                    let code = language.code;
                    let workspace = workspace.clone();
                    let selected = code == current;
                    let label = if language.english_name == language.native_name {
                        language.native_name.to_string()
                    } else {
                        format!("{} · {}", language.native_name, language.english_name)
                    };
                    menu = menu.item(PopupMenuItem::new(label).checked(selected).on_click(
                        move |_, window, cx| {
                            workspace
                                .update(cx, |this, cx| this.on_set_ui_language(code, window, cx));
                        },
                    ));
                }
                menu
            })
            .into_any_element()
    }

    /// Editor theme picker: "match interface" plus presets grouped by dark / light.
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
                let mut menu = menu.accessibility_label(ui_text(&ui_language, "Editor theme"));
                let match_workspace = workspace.clone();
                menu = menu.item(
                    PopupMenuItem::new(ui_text(&ui_language, "Match interface theme"))
                        .checked(current.is_empty())
                        .on_click(move |_, _, cx| {
                            match_workspace
                                .update(cx, |this, cx| this.on_select_editor_theme(None, cx));
                        }),
                );
                menu = menu.separator();
                menu = menu.label(ui_text(&ui_language, "Dark themes"));
                for preset in ThemePreset::all().into_iter().filter(|p| p.is_dark()) {
                    let workspace = workspace.clone();
                    let selected = preset.id() == current;
                    menu = menu.item(
                        PopupMenuItem::new(preset.label())
                            .checked(selected)
                            .on_click(move |_, _, cx| {
                                workspace.update(cx, |this, cx| {
                                    this.on_select_editor_theme(Some(preset), cx)
                                });
                            }),
                    );
                }
                menu = menu.separator();
                menu = menu.label(ui_text(&ui_language, "Light themes"));
                for preset in ThemePreset::all().into_iter().filter(|p| !p.is_dark()) {
                    let workspace = workspace.clone();
                    let selected = preset.id() == current;
                    menu = menu.item(
                        PopupMenuItem::new(preset.label())
                            .checked(selected)
                            .on_click(move |_, _, cx| {
                                workspace.update(cx, |this, cx| {
                                    this.on_select_editor_theme(Some(preset), cx)
                                });
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }
}

impl SettingsSection {
    pub(crate) fn all() -> [Self; 5] {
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
}

fn section_matches(section: SettingsSection, query: &str, ui_language: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    if setting_matches(query, ui_language, section.label(), "", "") {
        return true;
    }
    match section {
        SettingsSection::Appearance => {
            setting_matches(
                query,
                ui_language,
                "Interface theme",
                "Choose the interface theme and code editor theme.",
                "theme appearance color colors dark light preset",
            ) || setting_matches(
                query,
                ui_language,
                "Editor theme",
                "Theme used by code editors only",
                "editor theme syntax highlight code color",
            )
        }
        SettingsSection::Interface => {
            setting_matches(
                query,
                ui_language,
                "Interface language",
                "Choose the language used by the interface",
                "language locale i18n translation",
            ) || setting_matches(
                query,
                ui_language,
                "Window controls",
                "Choose which side of the title bar shows the window buttons.",
                "window controls buttons minimize maximize close title bar left right system auto position",
            ) || setting_matches(
                query,
                ui_language,
                "Tab close button",
                "Choose which side of each tab shows the close button.",
                "tab close button left right system auto position",
            ) || setting_matches(
                query,
                ui_language,
                "Show preview pane",
                "Open the documentation preview beside the editor.",
                "preview split pane layout",
            ) || setting_matches(
                query,
                ui_language,
                "Follow editor cursor",
                "Sync the preview pane to the operation or schema under the cursor by default.",
                "follow cursor sync scroll preview",
            ) || setting_matches(
                query,
                ui_language,
                "Compact rows",
                "Tighter row heights in endpoint lists, request tables and response headers.",
                "density compact spacing table list row height",
            )
        }
        SettingsSection::Editor => {
            setting_matches(
                query,
                ui_language,
                "Show line numbers",
                "Show line numbers in document and request-body editors.",
                "gutter line numbers",
            ) || setting_matches(
                query,
                ui_language,
                "Word wrap",
                "Wrap long lines inside code editors instead of scrolling horizontally.",
                "soft wrap word wrap lines",
            ) || setting_matches(
                query,
                ui_language,
                "Indent size",
                "Spaces per indentation level for editing and formatting.",
                "indent tab size spaces 2 4 formatting",
            ) || setting_matches(
                query,
                ui_language,
                "Vim mode",
                "Use Vim-style normal and insert modes in the editor.",
                "vim ctrl keys ambiguous mapping timeout modal",
            ) || setting_matches(
                query,
                ui_language,
                "Typography",
                "Editor font size and line spacing",
                "font size line spacing height typography px",
            )
        }
        SettingsSection::Requests => {
            setting_matches(
                query,
                ui_language,
                "Validation size limit",
                "Larger documents skip automatic validation. Choose 1–100 MiB.",
                "validation size limit mib large spec",
            ) || setting_matches(
                query,
                ui_language,
                "Request timeout",
                "Maximum time to wait for an API response. Choose 1–300 seconds.",
                "http request timeout seconds network",
            ) || setting_matches(
                query,
                ui_language,
                "Follow HTTP redirects",
                "Automatically follow 3xx redirect responses when sending API requests.",
                "redirect 3xx http follow",
            ) || setting_matches(
                query,
                ui_language,
                "Allow self-signed TLS on localhost",
                "Skip TLS certificate verification only for https://localhost and 127.0.0.1.",
                "tls ssl certificate self-signed localhost 127.0.0.1 insecure https",
            ) || setting_matches(
                query,
                ui_language,
                "Proto include paths",
                "Extra directories used to resolve imports in .proto files.",
                "grpc protobuf proto import include directory path",
            )
        }
        SettingsSection::Advanced => {
            setting_matches(
                query,
                ui_language,
                "Settings file",
                "Config file locations and diagnostics.",
                "settings.json vimrc vimcorerc config path open",
            ) || setting_matches(
                query,
                ui_language,
                "Data & privacy",
                "Clear recent files and request history.",
                "recent files request history clear privacy data",
            ) || setting_matches(
                query,
                ui_language,
                "Restore all settings",
                "Restoring a section resets its settings to their defaults.",
                "reset defaults restore all",
            )
        }
    }
}
