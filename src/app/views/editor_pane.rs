//! Editor pane content: document toolbar and editor.

use super::*;

impl Workspace {
    pub(crate) fn render_editor_content(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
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
                        .gap(px(space::SM))
                        .px(px(space::MD))
                        .py(px(space::XS))
                        .when(compact_editor_toolbar, |this| {
                            this.gap(px(space::XS)).px(px(space::SM))
                        })
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().muted)
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(space::XS))
                                .p(px(space::XS))
                                .flex_none()
                                .rounded_lg()
                                .border_1()
                                .border_color(
                                    cx.theme().border.opacity(opacity::BORDER_SUBTLE),
                                )
                                .bg(cx.theme().background)
                                .child(toolbar_button(
                                    "editor-save",
                                    assets::IconName::Save,
                                    ui_text(&ui_language, "Save"),
                                    !compact_editor_toolbar,
                                    ui_text(&ui_language, "Save API document"),
                                    ui_text(&ui_language, "Save API document"),
                                    cx.listener(|this, _, window, cx| {
                                        this.save_active(window, cx);
                                    }),
                                ))
                                .child(toolbar_button(
                                    "editor-format",
                                    assets::IconName::FileCode,
                                    ui_text(&ui_language, "Format"),
                                    !compact_editor_toolbar,
                                    ui_text(&ui_language, "Format API document"),
                                    ui_text(&ui_language, "Format API document"),
                                    cx.listener(|this, _, window, cx| {
                                        this.format_active(window, cx);
                                    }),
                                ))
                                .child(toolbar_button(
                                    "editor-validate",
                                    assets::IconName::Check,
                                    ui_text(&ui_language, "Validate API"),
                                    !compact_editor_toolbar,
                                    ui_text(&ui_language, "Validate API"),
                                    ui_text(
                                        &ui_language,
                                        "Validate API including remote references",
                                    ),
                                    cx.listener(|this, _, _, cx| {
                                        this.validate_active(true, cx);
                                    }),
                                ))
                                .child(toolbar_button(
                                    "editor-search",
                                    assets::IconName::Search,
                                    ui_text(&ui_language, "Search API document"),
                                    false,
                                    ui_text(&ui_language, "Search API document"),
                                    ui_text(&ui_language, "Search API document"),
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(editor) = this
                                            .active()
                                            .map(|document| document.editor.clone())
                                        {
                                            editor.update(cx, |state, cx| {
                                                state.open_search(false, cx);
                                            });
                                        }
                                    }),
                                )),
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
