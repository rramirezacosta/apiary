//! Keyboard-shortcuts overlay.

use super::*;

impl Workspace {
    pub(crate) fn render_shortcuts_overlay(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let modifier_label = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        if self.shortcuts_open {
            let mut rows = SHORTCUT_ROWS
                .iter()
                .map(|(label, keys)| {
                    (
                        ui_text(&ui_language, label),
                        format!("{modifier_label}{}", shortcut_display(keys)),
                    )
                })
                .collect::<Vec<_>>();
            rows.push((ui_text(&ui_language, "Dismiss overlay"), "Esc".to_string()));
            v_flex()
                .id("shortcuts-overlay")
                .w(px(overlay::WIDTH))
                .max_h(px(overlay::MAX_HEIGHT))
                .gap_2()
                .p_3()
                .rounded(cx.theme().radius_lg)
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().background)
                .shadow_xl()
                .role(Role::Dialog)
                .aria_label(ui_text(&ui_language, "Keyboard shortcuts"))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::BOLD)
                                .child(ui_text(&ui_language, "Keyboard shortcuts")),
                        )
                        .child(
                            Button::new("close-shortcuts")
                                .icon(assets::IconName::Close)
                                .ghost()
                                .small()
                                .accessibility_label(ui_text(&ui_language, "Close"))
                                .tooltip(ui_text(&ui_language, "Close"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.shortcuts_open = false;
                                    cx.notify();
                                })),
                        ),
                )
                .children(rows.into_iter().map(|(label, shortcut)| {
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .py_1()
                        .child(div().child(label))
                        .child(Kbd::label(shortcut))
                }))
                .into_any_element()
        } else {
            div().into_any_element()
        }
    }
}
