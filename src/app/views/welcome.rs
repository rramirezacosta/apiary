//! Welcome screen shown when no document is being explored.

use super::*;

impl Workspace {
    pub(crate) fn render_welcome_screen(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let modifier_label = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        let focus_radius = cx.theme().radius_lg;
        let focus_ring = cx.theme().blue;
        let (sample_operations, sample_schemas) = sample_stats();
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
        v_flex()
            .size_full()
            .overflow_y_scrollbar()
            .items_center()
            .justify_center()
            .gap_3()
            .p_5()
            .child(
                div()
                    .rounded(cx.theme().radius_lg)
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().muted)
                    .p_3()
                    .child(
                        Icon::new(assets::IconName::Hexagon)
                            .large()
                            .text_color(cx.theme().blue),
                    ),
            )
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child(ui_text(&ui_language, "Welcome to Apiary")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(ui_text(&ui_language, "Open a specification or start with a sample.")),
            )
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(640.))
                    .gap_3()
                    .child(
                        v_flex()
                            .id("welcome-drop-zone")
                            .w_full()
                            .items_center()
                            .gap_1()
                            .px_4()
                            .py_5()
                            .rounded(cx.theme().radius_lg)
                            .border_1()
                            .border_dashed()
                            .border_color(cx.theme().border)
                            .bg(cx.theme().muted)
                            .cursor_pointer()
                            .aria_label(ui_text(&ui_language, "Open a file"))
                            .hover(|this| this.bg(cx.theme().list_hover))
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
                                Icon::new(assets::IconName::Upload)
                                    .large()
                                    .text_color(cx.theme().blue),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(ui_text(
                                        &ui_language,
                                        "Drag and drop an OpenAPI file here",
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(ui_text(&ui_language, "YAML or JSON · or click to browse")),
                            ),
                    )
                    .child(
                        panel_card(cx.theme())
                            .w_full()
                            .id("welcome-sample-card")
                            .cursor_pointer()
                            .aria_label(ui_text(&ui_language, "Load Pet Store sample"))
                            .hover(|this| this.bg(cx.theme().list_hover))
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
                                    .gap_3()
                                    .px_4()
                                    .py_3()
                                    .child(
                                        div()
                                            .flex_none()
                                            .rounded(cx.theme().radius)
                                            .border_1()
                                            .border_color(cx.theme().border)
                                            .bg(cx.theme().background)
                                            .p_2()
                                            .child(
                                                Icon::new(assets::IconName::PawPrint)
                                                    .text_color(cx.theme().blue),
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
                                                    .child(ui_text(&ui_language, "Load Pet Store sample")),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(ui_text(
                                                        &ui_language,
                                                        "A small API to explore endpoint documentation and schemas.",
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!(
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
                                            )),
                                    )
                                    .child(
                                        Icon::new(assets::IconName::ChevronRight)
                                            .flex_none()
                                            .small()
                                            .text_color(cx.theme().muted_foreground),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .justify_center()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Button::new("welcome-open-file")
                                            .label(ui_text(&ui_language, "Open a file"))
                                            .primary()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.open_file_dialog(window, cx);
                                            })),
                                    )
                                    .child(Kbd::label(format!("{modifier_label}O"))),
                            )
                            .child(
                                Button::new("welcome-open-url")
                                    .label(ui_text(&ui_language, "Open URL"))
                                    .outline()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_url_dialog(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("welcome-new-document")
                                    .label(ui_text(&ui_language, "Start with a blank API"))
                                    .ghost()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.welcome_screen = false;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(!recent_files.is_empty(), |this| {
                        this.child(
                            v_flex()
                                .w_full()
                                .gap_1()
                                .pt_1()
                                .child(micro_label(
                                    ui_text(&ui_language, "Recent documents"),
                                    cx.theme().muted_foreground,
                                ))
                                .children(recent_files.iter().enumerate().map(|(index, path)| {
                                    let path_for_open = path.clone();
                                    let label = path
                                        .file_name()
                                        .and_then(|name| name.to_str())
                                        .unwrap_or_else(|| path.to_str().unwrap_or("Recent file"))
                                        .to_string();
                                    let path_label = path.display().to_string();
                                    panel_card(cx.theme())
                                        .w_full()
                                        .id(format!("welcome-recent-{index}"))
                                        .cursor_pointer()
                                        .aria_label(format!(
                                            "{} {}",
                                            ui_text(&ui_language, "Open recent file"),
                                            path_label
                                        ))
                                        .px_3()
                                        .py_2()
                                        .hover(|this| this.bg(cx.theme().list_hover))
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
                                                .gap_2()
                                                .child(
                                                    Icon::new(assets::IconName::FileCode)
                                                        .flex_none()
                                                        .small()
                                                        .text_color(cx.theme().blue),
                                                )
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(label),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .truncate()
                                                        .font_family(cx.theme().mono_font_family.clone())
                                                        .text_xs()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child(path_label),
                                                ),
                                        )
                                        .into_any_element()
                                })),
                        )
                    })
                    .child(
                        v_flex()
                            .gap_1()
                            .pt_1()
                            .children([
                                "Tip: drag a file into this window to open it.",
                            ].into_iter().map(|tip| {
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Icon::new(assets::IconName::Lightbulb)
                                            .flex_none()
                                            .xsmall()
                                            .text_color(cx.theme().muted_foreground),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(ui_text(&ui_language, tip)),
                                    )
                                    .into_any_element()
                            })),
                    ),
            )
            .into_any_element()
    }
}
