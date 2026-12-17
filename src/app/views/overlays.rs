//! Command palette and keyboard-shortcuts overlays.

use super::*;

impl Workspace {
    pub(crate) fn render_command_overlay(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let modifier_label = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        if self.shortcuts_open {
            // Generated from the same table the palette renders, so the two
            // overlays can never disagree about a shortcut.
            let mut rows = PaletteCommand::ALL
                .iter()
                .filter_map(|command| {
                    command.shortcut().map(|keys| {
                        (
                            ui_text(&ui_language, command.label()),
                            format!("{modifier_label}{}", shortcut_display(keys)),
                        )
                    })
                })
                .collect::<Vec<_>>();
            rows.push((
                ui_text(&ui_language, "Command palette"),
                format!(
                    "{modifier_label}{}",
                    shortcut_display(shortcut_key::COMMAND_PALETTE)
                ),
            ));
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
        } else if self.command_palette_open {
            let query = self.command_palette_input.read(cx).value().to_string();
            let commands = matching_palette_commands(&query);
            let selected = self.palette_selected.min(commands.len().saturating_sub(1));
            let theme = cx.theme().clone();
            let mut rows: Vec<AnyElement> = Vec::new();
            for section in PaletteSection::ALL {
                let section_commands = commands
                    .iter()
                    .copied()
                    .filter(|command| command.section() == section)
                    .collect::<Vec<_>>();
                if section_commands.is_empty() {
                    continue;
                }
                rows.push(micro_label(
                    ui_text(&ui_language, section.label()),
                    theme.muted_foreground,
                ));
                for command in section_commands {
                    let index = commands
                        .iter()
                        .position(|candidate| *candidate == command)
                        .unwrap_or(0);
                    let disabled = command.disabled_reason(self).is_some();
                    let shortcut = command
                        .shortcut()
                        .map(|keys| format!("{modifier_label}{}", shortcut_display(keys)));
                    rows.push(
                        h_flex()
                            .id(("palette-row", index))
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .rounded(theme.radius)
                            .px_2()
                            .py_1()
                            .when(index == selected, |this| this.bg(theme.list_hover))
                            .role(Role::ListBoxOption)
                            .aria_selected(index == selected)
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered && this.palette_selected != index {
                                    this.palette_selected = index;
                                    cx.notify();
                                }
                            }))
                            .child(
                                Button::new(format!("palette-command-{:?}", command))
                                    .label(ui_text(&ui_language, command.label()))
                                    .ghost()
                                    .w_full()
                                    .disabled(disabled)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.run_palette_command(command, window, cx);
                                    })),
                            )
                            .when_some(shortcut, |this, shortcut| {
                                this.child(Kbd::label(shortcut))
                            })
                            .into_any_element(),
                    );
                }
            }
            v_flex()
                .id("command-palette")
                .w(px(overlay::WIDTH))
                .max_h(px(overlay::MAX_HEIGHT))
                .gap_2()
                .p_3()
                .rounded(theme.radius_lg)
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .shadow_xl()
                .role(Role::Dialog)
                .aria_label(ui_text(&ui_language, "Command palette"))
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    let query = this.command_palette_input.read(cx).value().to_string();
                    let commands = matching_palette_commands(&query);
                    if commands.is_empty() {
                        return;
                    }
                    let last = commands.len() - 1;
                    let current = this.palette_selected.min(last);
                    match event.keystroke.key.as_str() {
                        "up" => {
                            this.palette_selected = if current == 0 { last } else { current - 1 };
                            cx.stop_propagation();
                            cx.notify();
                        }
                        "down" => {
                            this.palette_selected = if current == last { 0 } else { current + 1 };
                            cx.stop_propagation();
                            cx.notify();
                        }
                        "enter" => {
                            this.run_palette_command(commands[current], window, cx);
                            cx.stop_propagation();
                        }
                        _ => {}
                    }
                }))
                .child(Input::new(&self.command_palette_input).w_full())
                .children(rows)
                .when(commands.is_empty(), |this| {
                    this.child(empty_state(
                        assets::IconName::Search,
                        ui_text(&ui_language, "No matching commands"),
                        ui_text(&ui_language, "Try a different search."),
                        Vec::new(),
                        &theme,
                    ))
                })
                .into_any_element()
        } else {
            div().into_any_element()
        }
    }
}
