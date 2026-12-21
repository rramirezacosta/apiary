//! Welcome screen shown when no document is being explored.

use super::*;

fn shorten_parent_path(path: &Path) -> String {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => return String::new(),
    };
    let display = parent.display().to_string();
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    if let Some(home_dir) = home {
        if let Ok(stripped) = parent.strip_prefix(&home_dir) {
            if stripped.as_os_str().is_empty() {
                return "~".to_string();
            }
            return format!("~/{}", stripped.display());
        }
    }
    display
}

fn action_icon_badge(icon: assets::IconName, theme: &Theme) -> Div {
    div()
        .flex_none()
        .rounded(theme.radius)
        .border_1()
        .border_color(theme.border.opacity(opacity::BORDER))
        .bg(theme.background)
        .p_2()
        .child(Icon::new(icon).small().text_color(theme.blue))
}

impl Workspace {
    pub(crate) fn render_welcome_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let modifier_label = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        let compact = window.bounds().size.width.as_f32() < welcome_layout::COMPACT_WIDTH;
        let theme = cx.theme().clone();
        let focus_radius = theme.radius_lg;
        let focus_ring = theme.blue;
        let list_hover = theme.list_hover;
        let border_hover = theme.blue.opacity(0.55);
        let (sample_operations, sample_schemas) = sample_stats();
        let sample_meta = format!(
            "{} {} · {} {}",
            sample_operations,
            ui_text(
                &ui_language,
                if sample_operations == 1 {
                    "endpoint"
                } else {
                    "endpoints"
                },
            ),
            sample_schemas,
            ui_text(
                &ui_language,
                if sample_schemas == 1 {
                    "schema"
                } else {
                    "schemas"
                },
            ),
        );

        let mut recent_files = Vec::new();
        for path in &self.settings.recent_files {
            let exists = *self
                .recent_files_exist_cache
                .entry(path.clone())
                .or_insert_with(|| path.exists());
            if exists {
                recent_files.push(path.clone());
                if recent_files.len() >= 6 {
                    break;
                }
            }
        }

        let hero = v_flex()
            .items_center()
            .gap_2()
            .pb_1()
            .child(
                div()
                    .size(px(welcome_layout::LOGO_SIZE))
                    .rounded(px(18.))
                    .border_1()
                    .border_color(theme.border)
                    .shadow_sm()
                    .overflow_hidden()
                    .child(
                        img(app_logo_image())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(type_scale::DISPLAY))
                            .font_weight(FontWeight::BOLD)
                            .child("Apiary"),
                    )
                    .child(
                        div()
                            .rounded_full()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.muted)
                            .px_2()
                            .py_0p5()
                            .font_family(theme.mono_font_family.clone())
                            .text_size(px(type_scale::MICRO))
                            .text_color(theme.muted_foreground)
                            .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                    ),
            )
            .child(
                div()
                    .text_center()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(ui_text(
                        &ui_language,
                        "Native OpenAPI editor, validator, and API explorer.",
                    )),
            );

        let drop_zone = div()
            .id("welcome-drop-zone")
            .w_full()
            .rounded(theme.radius_lg)
            .border_1()
            .border_dashed()
            .border_color(theme.border)
            .bg(theme.muted)
            .px_5()
            .py_4()
            .cursor_pointer()
            .aria_label(ui_text(&ui_language, "Open a file"))
            .hover(move |this| this.bg(list_hover).border_color(border_hover).shadow_sm())
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style
                    .border_color(focus_ring)
                    .bg(focus_ring.opacity(0.08))
            })
            .focusable()
            .tab_stop(true)
            .focus_visible(move |style| {
                style
                    .rounded(focus_radius)
                    .border_2()
                    .border_color(focus_ring)
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if is_activation_key(event) {
                    this.open_file_dialog(window, cx);
                }
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_file_dialog(window, cx);
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_none()
                                    .rounded(theme.radius)
                                    .border_1()
                                    .border_color(theme.blue.opacity(0.35))
                                    .bg(theme.blue.opacity(opacity::BADGE_FILL))
                                    .p_2p5()
                                    .child(
                                        Icon::new(assets::IconName::Upload)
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
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(ui_text(
                                                &ui_language,
                                                "Open or drop an OpenAPI file",
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(ui_text(
                                                &ui_language,
                                                "OpenAPI 3.0 · 3.1 · Swagger 2.0 · YAML or JSON",
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .rounded(theme.radius)
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.background)
                                    .px_2p5()
                                    .py_1()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(ui_text(&ui_language, "Browse")),
                            )
                            .child(Kbd::label(format!("{modifier_label}O"))),
                    ),
            );

        let open_url_card = panel_card(&theme)
            .id("welcome-open-url")
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_2()
            .cursor_pointer()
            .aria_label(ui_text(&ui_language, "Open URL"))
            .hover(move |this| this.bg(list_hover).border_color(border_hover).shadow_sm())
            .focusable()
            .tab_stop(true)
            .focus_visible(move |style| {
                style
                    .rounded(focus_radius)
                    .border_2()
                    .border_color(focus_ring)
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if is_activation_key(event) {
                    this.open_url_dialog(window, cx);
                }
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_url_dialog(window, cx);
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(action_icon_badge(assets::IconName::Globe, &theme))
                    .child(
                        Icon::new(assets::IconName::ChevronRight)
                            .xsmall()
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(ui_text(&ui_language, "Open URL")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(ui_text(
                                &ui_language,
                                "Fetch a specification from a remote URL.",
                            )),
                    ),
            );

        let blank_api_card = panel_card(&theme)
            .id("welcome-new-document")
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_2()
            .cursor_pointer()
            .aria_label(ui_text(&ui_language, "Start with a blank API"))
            .hover(move |this| this.bg(list_hover).border_color(border_hover).shadow_sm())
            .focusable()
            .tab_stop(true)
            .focus_visible(move |style| {
                style
                    .rounded(focus_radius)
                    .border_2()
                    .border_color(focus_ring)
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if is_activation_key(event) {
                    this.welcome_screen = false;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.welcome_screen = false;
                cx.notify();
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(action_icon_badge(assets::IconName::FileBraces, &theme))
                    .child(
                        Icon::new(assets::IconName::ChevronRight)
                            .xsmall()
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(ui_text(&ui_language, "Blank API")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(ui_text(
                                &ui_language,
                                "Start authoring a new OpenAPI document.",
                            )),
                    ),
            );

        let sample_card = panel_card(&theme)
            .id("welcome-sample-card")
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_2()
            .cursor_pointer()
            .aria_label(ui_text(&ui_language, "Load Pet Store sample"))
            .hover(move |this| this.bg(list_hover).border_color(border_hover).shadow_sm())
            .focusable()
            .tab_stop(true)
            .focus_visible(move |style| {
                style
                    .rounded(focus_radius)
                    .border_2()
                    .border_color(focus_ring)
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if is_activation_key(event) {
                    this.on_load_sample(&LoadSample, window, cx);
                }
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                this.on_load_sample(&LoadSample, window, cx);
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(action_icon_badge(assets::IconName::PawPrint, &theme))
                    .child(
                        div()
                            .font_family(theme.mono_font_family.clone())
                            .text_size(px(type_scale::MICRO))
                            .font_features(tabular_numbers())
                            .text_color(theme.muted_foreground)
                            .child(sample_meta),
                    ),
            )
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(ui_text(&ui_language, "Pet Store sample")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(ui_text(
                                &ui_language,
                                "Explore endpoint docs, schemas, and Try It.",
                            )),
                    ),
            );

        let action_cards: AnyElement = if compact {
            v_flex()
                .w_full()
                .gap_3()
                .child(open_url_card)
                .child(blank_api_card)
                .child(sample_card)
                .into_any_element()
        } else {
            h_flex()
                .w_full()
                .items_stretch()
                .gap_3()
                .child(open_url_card)
                .child(blank_api_card)
                .child(sample_card)
                .into_any_element()
        };

        let recent_count = recent_files.len();
        let recent_section = (!recent_files.is_empty()).then(|| {
            v_flex()
                .w_full()
                .gap_1p5()
                .pt_1()
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .px_0p5()
                        .child(micro_label(
                            ui_text(&ui_language, "Recent documents"),
                            theme.muted_foreground,
                        ))
                        .child(
                            Button::new("welcome-clear-recent")
                                .label(ui_text(&ui_language, "Clear"))
                                .ghost()
                                .xsmall()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.clear_recent_files(cx);
                                })),
                        ),
                )
                .child(
                    panel_card(&theme)
                        .w_full()
                        .overflow_hidden()
                        .children(recent_files.iter().enumerate().map(|(index, path)| {
                            let path_for_open = path.clone();
                            let label = path
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or_else(|| path.to_str().unwrap_or("Recent file"))
                                .to_string();
                            let full_path = path.display().to_string();
                            let parent_label = shorten_parent_path(path);
                            let is_last = index + 1 == recent_count;
                            div()
                                .id(format!("welcome-recent-{index}"))
                                .w_full()
                                .cursor_pointer()
                                .aria_label(format!(
                                    "{} {}",
                                    ui_text(&ui_language, "Open recent file"),
                                    full_path
                                ))
                                .px_3()
                                .py_2()
                                .when(!is_last, |this| {
                                    this.border_b_1()
                                        .border_color(theme.border.opacity(opacity::BORDER_SUBTLE))
                                })
                                .hover(move |this| this.bg(list_hover))
                                .focusable()
                                .tab_stop(true)
                                .focus_visible(move |style| {
                                    style
                                        .rounded(focus_radius)
                                        .border_2()
                                        .border_color(focus_ring)
                                })
                                .on_key_down(cx.listener({
                                    let path_for_key = path_for_open.clone();
                                    move |this, event: &KeyDownEvent, window, cx| {
                                        if is_activation_key(event) {
                                            this.open_path(&path_for_key, window, cx);
                                        }
                                    }
                                }))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_path(&path_for_open, window, cx);
                                }))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .items_center()
                                        .gap_2p5()
                                        .child(
                                            Icon::new(assets::IconName::FileCode)
                                                .flex_none()
                                                .small()
                                                .text_color(theme.blue),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(label),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .font_family(theme.mono_font_family.clone())
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(parent_label),
                                        )
                                        .child(
                                            Icon::new(assets::IconName::ChevronRight)
                                                .flex_none()
                                                .xsmall()
                                                .text_color(theme.muted_foreground),
                                        ),
                                )
                                .into_any_element()
                        })),
                )
        });

        let footer = h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap_3()
            .pt_1()
            .child(
                Button::new("welcome-shortcuts")
                    .icon(assets::IconName::Key)
                    .label(ui_text(&ui_language, "Keyboard shortcuts"))
                    .ghost()
                    .small()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.on_show_shortcuts(&ShowShortcuts, window, cx);
                    })),
            )
            .child(
                Button::new("welcome-settings")
                    .icon(assets::IconName::Settings2)
                    .label(ui_text(&ui_language, "Settings"))
                    .ghost()
                    .small()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.on_show_settings(&ShowSettings, window, cx);
                    })),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1p5()
                    .pl_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(ui_text(&ui_language, "Quick jump")),
                    )
                    .child(Kbd::label(format!("{modifier_label}K"))),
            );

        v_flex()
            .size_full()
            .overflow_y_scrollbar()
            .items_center()
            .justify_center()
            .px_6()
            .py_6()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(welcome_layout::MAX_WIDTH))
                    .items_center()
                    .gap_4()
                    .child(hero)
                    .child(drop_zone)
                    .child(action_cards)
                    .children(recent_section)
                    .child(footer),
            )
            .into_any_element()
    }
}
