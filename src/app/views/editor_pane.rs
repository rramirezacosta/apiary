//! Editor pane content: document toolbar and editor.

use super::*;
use crate::app::documents::{save_button_state, SaveButtonState};
use gpui_kit::component::button::DropdownButton;

/// Focuses the active editor and dispatches an editor action (`Undo`,
/// `Redo`, …) to it. The editor owns those handlers internally, so the
/// toolbar can only reach them through the focused window.
fn dispatch_editor_action(
    workspace: &mut Workspace,
    action: Box<dyn Action>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(editor) = workspace
        .active()
        .map(|document| document.editor.clone())
    else {
        return;
    };
    editor.update(cx, |state, cx| {
        state.focus_handle(cx).focus(window, cx);
    });
    window.dispatch_action(action, cx);
}

impl Workspace {
    pub(crate) fn render_editor_content(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let workspace_entity = cx.entity();
        let editor = self
            .active()
            .map(|document| document.editor.clone())
            .expect("workspace always has at least one document");
        let vim_visual = self.settings.vim_mode
            && self
                .active()
                .is_some_and(|document| document.vim_engine.summary().visual);
        let vim_cursor = self
            .settings
            .vim_mode
            .then(|| self.active().map(|document| document.vim_engine.summary()))
            .flatten()
            .and_then(|summary| {
                if summary.cursor_style != vim_engine::VimCursorStyle::Block {
                    return None;
                }
                let state = editor.read(cx);
                let text = state.value().to_string();
                let cursor_offset = if summary.visual {
                    vim_engine::position_to_byte_offset(
                        &text,
                        vim_engine::byte_offset_to_position(&text, summary.cursor_offset),
                    )
                } else {
                    vim_engine::position_to_byte_offset(&text, state.cursor_position())
                };
                let cursor_end = text
                    .get(cursor_offset..)
                    .and_then(|tail| tail.chars().next())
                    .filter(|character| *character != '\n' && *character != '\r')
                    .map_or(cursor_offset, |character| {
                        cursor_offset + character.len_utf8()
                    });
                state
                    .range_to_bounds(&(cursor_offset..cursor_end))
                    .map(|bounds| (bounds, summary.visual))
            });
        let vim_cursor_layer = vim_cursor.map(|(cursor_bounds, _visual)| {
            let color = cx.theme().blue;
            let minimum_block_width = px(self.settings.editor_font_size as f32 * 0.6);
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let bounds = Bounds::new(
                        cursor_bounds.origin,
                        size(
                            cursor_bounds.size.width.max(minimum_block_width),
                            cursor_bounds.size.height,
                        ),
                    );
                    window.paint_quad(fill(bounds, color));
                },
            )
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .left_0()
        });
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
        let toolbar_tier = toolbar_tier(editor_width);
        let compact_editor_toolbar = toolbar_tier != ToolbarTier::Wide;
        let overflow_editor_toolbar = toolbar_tier == ToolbarTier::Overflow;
        let show_labels = toolbar_tier == ToolbarTier::Wide;
        let validation_state = self
            .active()
            .map(|document| document.validation_state)
            .unwrap_or_default();
        let validation_pending = validation_state.is_pending();
        let diagnostics_count = self
            .active()
            .map(|document| document.spec_diagnostics.len())
            .unwrap_or(0);
        let validation = validation_indicator(
            validation_state,
            diagnostics_count,
            &ui_language,
            cx.theme(),
        );
        // `api_info` is only kept when the last analysis parsed the document,
        // so it gates Format without re-parsing on every frame.
        let format_available = self
            .active()
            .is_some_and(|document| document.api_info.is_some());
        let save_state = self.active().map_or(SaveButtonState::Saved, |document| {
            let extension_matches = document
                .path
                .as_ref()
                .is_none_or(|path| language_for_path(path, "") == document.language);
            save_button_state(
                document.dirty,
                document.path.is_some(),
                extension_matches,
                document.external_change,
            )
        });
        let open_search =
            |workspace: &mut Workspace, replace: bool, cx: &mut Context<Workspace>| {
                if let Some(editor) =
                    workspace.active().map(|document| document.editor.clone())
                {
                    editor.update(cx, |state, cx| {
                        state.open_search(replace, cx);
                    });
                }
            };
        if self.welcome_screen {
            self.render_welcome_screen(cx)
        } else {
            let save_label = if save_state == SaveButtonState::Saved {
                ui_text(&ui_language, "Saved")
            } else {
                ui_text(&ui_language, "Save")
            };
            let save_tooltip = if save_state == SaveButtonState::Saved {
                ui_text(&ui_language, "No unsaved changes")
            } else {
                ui_text(&ui_language, "Save API document")
            };
            let save_button = toolbar_button(
                "editor-save",
                if save_state == SaveButtonState::Saved {
                    assets::IconName::Check
                } else {
                    assets::IconName::Save
                },
                save_label.clone(),
                show_labels || save_state == SaveButtonState::Dirty,
                save_label,
                save_tooltip.clone(),
                cx.listener(|this, _, window, cx| {
                    this.save_active(window, cx);
                }),
            )
            .disabled(save_state == SaveButtonState::Saved)
            .when(save_state == SaveButtonState::Dirty, |button| {
                button.primary()
            })
            .tooltip_with_action(save_tooltip, &SaveDocument, Some(WORKSPACE_CONTEXT));
            let mut controls = h_flex()
                .items_center()
                .gap(px(space::XS))
                .flex_none()
                .child(
                    toolbar_button(
                        "editor-undo",
                        assets::IconName::Undo,
                        ui_text(&ui_language, "Undo"),
                        false,
                        ui_text(&ui_language, "Undo"),
                        ui_text(&ui_language, "Undo"),
                        cx.listener(|this, _, window, cx| {
                            dispatch_editor_action(this, Box::new(Undo), window, cx);
                        }),
                    ),
                )
                .child(
                    toolbar_button(
                        "editor-redo",
                        assets::IconName::Redo,
                        ui_text(&ui_language, "Redo"),
                        false,
                        ui_text(&ui_language, "Redo"),
                        ui_text(&ui_language, "Redo"),
                        cx.listener(|this, _, window, cx| {
                            dispatch_editor_action(this, Box::new(Redo), window, cx);
                        }),
                    ),
                )
                .child(toolbar_divider(cx.theme()))
                .child(save_button)
                .child(toolbar_divider(cx.theme()));
            let problems_open = self.diagnostics_open;
            let problems_toggle_label = if problems_open {
                ui_text(&ui_language, "Hide Problems panel")
            } else {
                ui_text(&ui_language, "Show Problems panel")
            };
            let validate_button = toolbar_button(
                "editor-validate",
                validation.icon,
                ui_text(&ui_language, "Problems"),
                show_labels,
                format!("{problems_toggle_label}, {}", validation.tooltip),
                validation.tooltip.clone(),
                cx.listener(|this, _, _, cx| {
                    this.diagnostics_open = !this.diagnostics_open;
                    cx.notify();
                }),
            )
            .loading(validation_pending)
            .when(diagnostics_count > 0, |button| {
                button.child(diagnostics_badge(diagnostics_count, cx.theme()))
            });
            if overflow_editor_toolbar {
                // Narrowest tier: keep Save and Search inline, everything
                // else moves into one overflow menu so the row never wraps.
                let search_button = toolbar_button(
                    "editor-search",
                    assets::IconName::Search,
                    ui_text(&ui_language, "Search API document"),
                    false,
                    ui_text(&ui_language, "Search API document"),
                    ui_text(&ui_language, "Search API document"),
                    cx.listener(move |this, _, _, cx| {
                        open_search(this, false, cx);
                    }),
                )
                .tooltip_with_action(
                    ui_text(&ui_language, "Search API document"),
                    &SearchDocument,
                    Some(WORKSPACE_CONTEXT),
                );
                let overflow_button = Button::new("editor-overflow")
                    .icon(assets::IconName::Ellipsis)
                    .ghost()
                    .small()
                    .accessibility_label(ui_text(&ui_language, "More document actions"))
                    .tooltip(ui_text(&ui_language, "More document actions"))
                    .dropdown_menu_with_anchor(Anchor::BottomLeft, {
                        let workspace = workspace_entity.clone();
                        let menu_language = ui_language.clone();
                        move |menu, _, _| {
                            let format_workspace = workspace.clone();
                            let validate_workspace = workspace.clone();
                            let remote_workspace = workspace.clone();
                            let replace_workspace = workspace.clone();
                            menu.accessibility_label(ui_text(
                                &menu_language,
                                "More document actions",
                            ))
                            .item(
                                PopupMenuItem::new(ui_text(&menu_language, "Format"))
                                    .disabled(!format_available)
                                    .on_click(move |_, window, app| {
                                        let _ = format_workspace.update(app, |this, cx| {
                                            this.format_active(window, cx);
                                        });
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(ui_text(&menu_language, "Validate API"))
                                    .on_click(move |_, _, app| {
                                        let _ = validate_workspace.update(app, |this, cx| {
                                            this.validate_active(false, cx);
                                        });
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(ui_text(
                                    &menu_language,
                                    "Validate with remote references",
                                ))
                                .on_click(move |_, _, app| {
                                    let _ = remote_workspace.update(app, |this, cx| {
                                        this.validate_active(true, cx);
                                    });
                                }),
                            )
                            .item(
                                PopupMenuItem::new(ui_text(&menu_language, "Find and replace"))
                                    .on_click(move |_, _, app| {
                                        let _ = replace_workspace.update(app, |this, cx| {
                                            open_search(this, true, cx);
                                        });
                                    }),
                            )
                        }
                    });
                controls = controls
                    .child(validate_button)
                    .child(search_button)
                    .child(overflow_button);
            } else {
                let format_button = toolbar_button(
                    "editor-format",
                    assets::IconName::FileCode,
                    ui_text(&ui_language, "Format"),
                    show_labels,
                    ui_text(&ui_language, "Format API document"),
                    ui_text(&ui_language, "Format API document"),
                    cx.listener(|this, _, window, cx| {
                        this.format_active(window, cx);
                    }),
                )
                .disabled(!format_available)
                .tooltip_with_action(
                    ui_text(&ui_language, "Format API document"),
                    &FormatDocument,
                    Some(WORKSPACE_CONTEXT),
                );
                let validate_control = DropdownButton::new("editor-validate-menu")
                    .button(validate_button)
                    .dropdown_menu_with_anchor(Anchor::BottomLeft, {
                        let workspace = workspace_entity.clone();
                        let menu_language = ui_language.clone();
                        move |menu, _, _| {
                            let local_workspace = workspace.clone();
                            let remote_workspace = workspace.clone();
                            menu.accessibility_label(ui_text(
                                &menu_language,
                                "More validation options",
                            ))
                            .item(
                                PopupMenuItem::new(ui_text(&menu_language, "Validate API"))
                                    .on_click(move |_, _, app| {
                                        let _ = local_workspace.update(app, |this, cx| {
                                            this.validate_active(false, cx);
                                        });
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(ui_text(
                                    &menu_language,
                                    "Validate with remote references",
                                ))
                                .on_click(move |_, _, app| {
                                    let _ = remote_workspace.update(app, |this, cx| {
                                        this.validate_active(true, cx);
                                    });
                                }),
                            )
                        }
                    })
                    .menu_accessibility_label(ui_text(&ui_language, "More validation options"));
                let search_button = toolbar_button(
                    "editor-search",
                    assets::IconName::Search,
                    ui_text(&ui_language, "Search API document"),
                    false,
                    ui_text(&ui_language, "Search API document"),
                    ui_text(&ui_language, "Search API document"),
                    cx.listener(move |this, _, _, cx| {
                        open_search(this, false, cx);
                    }),
                )
                .tooltip_with_action(
                    ui_text(&ui_language, "Search API document"),
                    &SearchDocument,
                    Some(WORKSPACE_CONTEXT),
                );
                let search_control = DropdownButton::new("editor-search-menu")
                    .button(search_button)
                    .dropdown_menu_with_anchor(Anchor::BottomLeft, {
                        let workspace = workspace_entity.clone();
                        let menu_language = ui_language.clone();
                        move |menu, _, _| {
                            let replace_workspace = workspace.clone();
                            menu.accessibility_label(ui_text(&menu_language, "Search options"))
                                .item(
                                    PopupMenuItem::new(ui_text(&menu_language, "Find and replace"))
                                        .on_click(move |_, _, app| {
                                            let _ = replace_workspace.update(app, |this, cx| {
                                                open_search(this, true, cx);
                                            });
                                        }),
                                )
                        }
                    })
                    .menu_accessibility_label(ui_text(&ui_language, "Search options"));
                controls = controls
                    .child(format_button)
                    .child(validate_control)
                    .child(search_control);
            }
            let preview_action = ui_text(
                &ui_language,
                if preview_visible {
                    "Hide API preview"
                } else {
                    "Show API preview"
                },
            );
            let preview_toggle = toolbar_button(
                "editor-toggle-preview",
                if preview_visible {
                    assets::IconName::PanelRightClose
                } else {
                    assets::IconName::PanelRightOpen
                },
                preview_action.clone(),
                show_labels,
                preview_action.clone(),
                preview_action.clone(),
                cx.listener(|this, _, window, cx| {
                    this.on_toggle_preview(&TogglePreview, window, cx);
                }),
            )
            .tooltip_with_action(preview_action, &TogglePreview, Some(WORKSPACE_CONTEXT));
            v_flex()
                .size_full()
                .child(
                    h_flex()
                        .id("document-toolbar")
                        .w_full()
                        .flex_none()
                        .items_center()
                        .h(px(chrome::CONTROL + 2. * space::XS))
                        .gap(px(space::SM))
                        .px(px(space::MD))
                        .when(compact_editor_toolbar, |this| {
                            this.gap(px(space::XS)).px(px(space::SM))
                        })
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().muted)
                        .role(Role::Toolbar)
                        .aria_label(ui_text(&ui_language, "Document actions"))
                        .child(controls)
                        .child(div().flex_1().min_w_0())
                        .child(preview_toggle),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .capture_key_down(cx.listener(Self::on_editor_key_down))
                        .when(vim_visual, |this| this.key_context(VIM_VISUAL_CONTEXT))
                        .child(
                            div()
                                .relative()
                                .size_full()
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
                                )
                                .when_some(vim_cursor_layer, |this, cursor| this.child(cursor)),
                        ),
                )
                .into_any_element()
        }
    }
}
