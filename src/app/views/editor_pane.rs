//! Editor pane content: document toolbar and editor.

use super::*;

impl Workspace {
    pub(crate) fn render_editor_content(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let workspace_entity = cx.entity();
        let document_language = self.active().map(|document| document.language).unwrap_or("yaml");
        let editor = self
            .active()
            .map(|document| document.editor.clone())
            .expect("workspace always has at least one document");
        let narrow_window = window.bounds().size.width.as_f32() < breakpoint::NARROW;
        let preview_visible = is_preview_visible(
            self.pane_layout,
            self.settings.show_preview,
            self.welcome_screen,
            narrow_window,
        );
        let editor_width = window.bounds().size.width.as_f32()
            - if preview_visible {
                self.settings.preview_width
            } else {
                0.
            };
        let compact_editor_toolbar = editor_width < breakpoint::COMPACT_TOOLBAR;
if self.welcome_screen {
                                                        self.render_welcome_screen(cx)
                                                    } else {
                                                        v_flex()
                                                            .size_full()
                                                            .child(
                                                                h_flex()
                                                                    .w_full()
                                                                    .flex_none()
                                                                    .flex_wrap()
                                                                    .items_center()
                                                                    .gap_2()
                                                                    .px_3()
                                                                    .py_1()
                                                                    .when(compact_editor_toolbar, |this| {
                                                                        this.gap_1().px_2()
                                                                    })
                                                                    .border_b_1()
                                                                    .border_color(cx.theme().border)
                                                                    .bg(cx.theme().muted)
                                                                    .child(
                                                                        h_flex()
                                                                            .items_center()
                                                                            .gap_1()
                                                                            .px_1()
                                                                            .py_1()
                                                                            .flex_none()
                                                                            .rounded_lg()
                                                                            .border_1()
                                                                            .border_color(cx.theme().border.opacity(opacity::BORDER_SUBTLE))
                                                                            .bg(cx.theme().background)
                                                                            .child(
                                                                                Button::new("editor-save")
                                                                                    .icon(assets::IconName::Save)
                                                                                    .when(!compact_editor_toolbar, |button| {
                                                                                        button.label(ui_text(&ui_language, "Save"))
                                                                                    })
                                                                                    .ghost()
                                                                                    .small()
                                                                                    .accessibility_label(ui_text(&ui_language, "Save API document"))
                                                                                    .tooltip(ui_text(&ui_language, "Save API document"))
                                                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                                                        this.save_active(window, cx);
                                                                                    })),
                                                                            )
                                                                            .child(
                                                                                Button::new("editor-format")
                                                                                    .icon(assets::IconName::FileCode)
                                                                                    .when(!compact_editor_toolbar, |button| {
                                                                                        button.label(ui_text(&ui_language, "Format"))
                                                                                    })
                                                                                    .ghost()
                                                                                    .small()
                                                                                    .accessibility_label(ui_text(&ui_language, "Format API document"))
                                                                                    .tooltip(ui_text(&ui_language, "Format API document"))
                                                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                                                        this.format_active(window, cx);
                                                                                    })),
                                                                            )
                                                                            .child(
                                                                                Button::new("editor-validate")
                                                                                    .icon(assets::IconName::Check)
                                                                                    .when(!compact_editor_toolbar, |button| {
                                                                                        button.label(ui_text(&ui_language, "Validate API"))
                                                                                    })
                                                                                    .ghost()
                                                                                    .small()
                                                                                    .accessibility_label(ui_text(&ui_language, "Validate API"))
                                                                                    .tooltip(ui_text(
                                                                                        &ui_language,
                                                                                        "Validate API including remote references",
                                                                                    ))
                                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                                        this.validate_active(true, cx);
                                                                                    })),
                                                                            )
                                                                            .child(
                                                                                Button::new("editor-search")
                                                                                    .icon(assets::IconName::Search)
                                                                                    .ghost()
                                                                                    .small()
                                                                                    .accessibility_label(ui_text(
                                                                                        &ui_language,
                                                                                        "Search API document",
                                                                                    ))
                                                                                    .tooltip(ui_text(
                                                                                        &ui_language,
                                                                                        "Search API document",
                                                                                    ))
                                                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                                                        if let Some(editor) = this
                                                                                            .active()
                                                                                            .map(|document| document.editor.clone())
                                                                                        {
                                                                                            editor.update(cx, |state, cx| {
                                                                                                state.open_search(false, cx);
                                                                                            });
                                                                                        }
                                                                                    })),
                                                                            )
                                                                    )
                                                                    .child(div().flex_1())
                                                                    .child(
                                                                        h_flex()
                                                                            .flex_none()
                                                                            .items_center()
                                                                            .gap_2()
                                                                            .child(
                                                                                div()
                                                                                    .w(px(1.))
                                                                                    .h(px(16.))
                                                                                    .flex_none()
                                                                                    .bg(cx.theme().border.opacity(opacity::BORDER)),
                                                                            )
                                                                            .child(
                                                                                h_flex()
                                                                                    .items_center()
                                                                                    .px_1()
                                                                                    .py_1()
                                                                                    .rounded_lg()
                                                                                    .border_1()
                                                                                    .border_color(cx.theme().border.opacity(opacity::BORDER_SUBTLE))
                                                                                    .bg(cx.theme().background)
                                                                                    .child(
                                                                                        Button::new("editor-convert")
                                                                                            .icon(assets::IconName::ArrowLeftRight)
                                                                                            .ghost()
                                                                                            .dropdown_caret(true)
                                                                                            .small()
                                                                                            .accessibility_label(ui_text(
                                                                                                &ui_language,
                                                                                                "Choose document format",
                                                                                            ))
                                                                                            .tooltip(ui_text(
                                                                                                &ui_language,
                                                                                                "Convert document format",
                                                                                            ))
                                                                                            .dropdown_menu_with_anchor(
                                                                                                Anchor::BottomRight,
                                                                                                {
                                                                                                    let workspace = workspace_entity.clone();
                                                                                                    let menu_language = ui_language.clone();
                                                                                                    let current = document_language;
                                                                                                    move |menu, _, _| {
                                                                                                        let json_workspace = workspace.clone();
                                                                                                        let yaml_workspace = workspace.clone();
                                                                                                        menu.accessibility_label(ui_text(
                                                                                                            &menu_language,
                                                                                                            "Choose document format",
                                                                                                        ))
                                                                                                        .item(
                                                                                                            PopupMenuItem::new(ui_text(
                                                                                                                &menu_language,
                                                                                                                "Convert to JSON",
                                                                                                            ))
                                                                                                            .checked(current == "json")
                                                                                                            .on_click(move |_, window, app| {
                                                                                                                let _ = json_workspace.update(
                                                                                                                    app,
                                                                                                                    |this, cx| {
                                                                                                                        this.convert_active(
                                                                                                                            "json", window, cx,
                                                                                                                        );
                                                                                                                    },
                                                                                                                );
                                                                                                            }),
                                                                                                        )
                                                                                                        .item(
                                                                                                            PopupMenuItem::new(ui_text(
                                                                                                                &menu_language,
                                                                                                                "Convert to YAML",
                                                                                                            ))
                                                                                                            .checked(current == "yaml")
                                                                                                            .on_click(move |_, window, app| {
                                                                                                                let _ = yaml_workspace.update(
                                                                                                                    app,
                                                                                                                    |this, cx| {
                                                                                                                        this.convert_active(
                                                                                                                            "yaml", window, cx,
                                                                                                                        );
                                                                                                                    },
                                                                                                                );
                                                                                                            }),
                                                                                                        )
                                                                                                    }
                                                                                                },
                                                                                            ),
                                                                                    ),
                                                                            ),
                                                                    ),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_h_0()
                                                                    .overflow_y_scrollbar()
                                                                    .capture_key_down(cx.listener(Self::on_editor_key_down))
                                                                    .child(
                                                                        Editor::new(&editor)
                                                                            .text_size(px(self.settings.editor_font_size as f32))
                                                                            .line_height(px(
                                                                                self.settings.editor_font_size as f32
                                                                                    * self.settings.editor_line_spacing_percent as f32
                                                                                    / 100.,
                                                                            ))
                                                                            .aria_label(ui_text(&ui_language, "Document editor"))
                                                                            .size_full(),
                                                                    ),
                                                            )
                                                            .into_any_element()
}
    }
}
