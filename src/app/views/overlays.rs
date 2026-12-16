//! Command palette and keyboard-shortcuts overlays.

use super::*;

impl Workspace {
    pub(crate) fn render_command_overlay(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        if self.shortcuts_open {
            let shortcut_mod = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
            v_flex()
                .w(px(520.))
                .max_h(px(620.))
                .gap_2()
                .p_3()
                .rounded(px(12.))
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().background)
                .shadow_xl()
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
                        .child(Button::new("close-shortcuts").label("×").ghost().on_click(
                            cx.listener(|this, _, _, cx| {
                                this.shortcuts_open = false;
                                cx.notify();
                            }),
                        )),
                )
                .children(
                    [
                        ("New document", "N"),
                        ("Open file", "O"),
                        ("Save", "S"),
                        ("Save as", "Shift+S"),
                        ("Close document", "W"),
                        ("Toggle preview", "Alt+P"),
                        ("Command palette", "Shift+P"),
                        ("Dismiss overlay", "Esc"),
                    ]
                    .into_iter()
                    .map(|(label, shortcut)| {
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .py_1()
                            .child(div().child(ui_text(&ui_language, label)))
                            .child(Kbd::label(if shortcut == "Esc" {
                                shortcut.to_string()
                            } else {
                                format!("{shortcut_mod}{shortcut}")
                            }))
                    }),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{shortcut_mod}Shift+P · {}", ui_text(&ui_language, "Command palette"))),
                )
                .into_any_element()
        } else if self.command_palette_open {
            let query = self.command_palette_input.read(cx).value().to_string();
            let commands = matching_palette_commands(&query);
            let no_matching_commands = commands.is_empty();
            v_flex()
                .w(px(520.))
                .max_h(px(620.))
                .gap_2()
                .p_3()
                .rounded(px(12.))
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().background)
                .shadow_xl()
                .child(Input::new(&self.command_palette_input).w_full())
                .children(commands.into_iter().map(|command| {
                    let label = ui_text(&ui_language, command.label());
                    let shortcut = command.shortcut().map(|shortcut| {
                        let modifier = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
                        format!("{modifier}{shortcut}")
                    });
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            Button::new(format!("palette-command-{:?}", command))
                                .label(label)
                                .ghost()
                                .w_full()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.run_palette_command(command, window, cx);
                                })),
                        )
                        .when_some(shortcut, |this, shortcut| {
                            this.child(Kbd::label(shortcut))
                        })
                }))
                .when(no_matching_commands, |this| {
                    this.child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .p_2()
                            .child(
                                Icon::new(assets::IconName::Search)
                                    .xsmall()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(ui_text(
                                        &self.settings.ui_language,
                                        "No matching commands",
                                    )),
                            ),
                    )
                })
                .into_any_element()
        } else {
            div().into_any_element()
        }
    }
}
