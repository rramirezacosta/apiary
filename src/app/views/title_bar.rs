//! Application title bar: tabs, command palette entry, menus and window controls.

use super::*;

impl Workspace {
    pub(crate) fn render_title_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let narrow_window = window.bounds().size.width.as_f32() < breakpoint::NARROW;
        let preview_visible = is_preview_visible(
            self.pane_layout,
            self.settings.show_preview,
            self.welcome_screen,
            narrow_window,
        );
        let preview_action = ui_text(
            &self.settings.ui_language,
            if preview_visible {
                "Hide API preview"
            } else {
                "Show API preview"
            },
        );
        let ui_language = self.settings.ui_language.clone();
        let menu_language = ui_language.clone();
        let window_corners = window_corner_radii(window, cx);
        let modifier_label = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        let palette_shortcut = format!(
            "{modifier_label}{}",
            shortcut_display(shortcut_key::COMMAND_PALETTE)
        );
        let palette_hover_bg = cx.theme().list_hover;
        let tab_border = cx.theme().border;
        let command_palette_button = div()
            .id("show-command-palette")
            .flex_none()
            .h(px(chrome::CONTROL))
            .flex()
            .items_center()
            .gap_2()
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().muted)
            .cursor_pointer()
            .aria_label(ui_text(&ui_language, "Command palette"))
            .hover(move |this| this.bg(palette_hover_bg))
            .child(
                Icon::new(assets::IconName::Search)
                    .flex_none()
                    .xsmall()
                    .text_color(cx.theme().muted_foreground),
            )
            .when(narrow_window, |this| {
                this.w(px(chrome::CONTROL)).px_1().justify_center()
            })
            .when(!narrow_window, |this| {
                this.w(px(230.))
                    .px_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(ui_text(&ui_language, "Search commands…")),
                    )
                    .child(Kbd::label(palette_shortcut.clone()))
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.on_show_command_palette(&ShowCommandPalette, window, cx);
            }))
            .into_any_element();
        let actions_menu = Button::new("actions-menu")
            .icon(assets::IconName::Menu)
            .tooltip(ui_text(&ui_language, "Actions"))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                menu.accessibility_label(ui_text(&menu_language, "Actions"))
                    .menu(ui_text(&menu_language, "New"), Box::new(NewDocument))
                    .menu(ui_text(&menu_language, "Open"), Box::new(OpenDocument))
                    .menu(ui_text(&menu_language, "Open URL…"), Box::new(OpenUrl))
                    .menu(ui_text(&menu_language, "Keyboard shortcuts"), Box::new(ShowShortcuts))
                    .menu(ui_text(&menu_language, "Settings"), Box::new(ShowSettings))
            })
            .into_any_element();
        let is_maximized = window.is_maximized();
        let window_controls = h_flex()
            .items_center()
            .gap_1()
            .children(
                self.window_controls_layout
                    .order
                    .iter()
                    .map(|control| match control {
                        WindowControl::Minimize => Button::new("window-minimize")
                            .icon(assets::IconName::WindowMinimize)
                            .ghost()
                            .small()
                            .w(px(chrome::WINDOW_CONTROL))
                            .h(px(chrome::WINDOW_CONTROL))
                            .rounded(px(crate::design::radius::WINDOW_CONTROL))
                            .accessibility_label(ui_text(&ui_language, "Minimize window"))
                            .tooltip(ui_text(&ui_language, "Minimize"))
                            .on_click(|_, window, _| window.minimize_window())
                            .into_any_element(),
                        WindowControl::Maximize => Button::new("window-maximize")
                            .icon(if is_maximized {
                                assets::IconName::WindowRestore
                            } else {
                                assets::IconName::WindowMaximize
                            })
                            .ghost()
                            .small()
                            .w(px(chrome::WINDOW_CONTROL))
                            .h(px(chrome::WINDOW_CONTROL))
                            .rounded(px(crate::design::radius::WINDOW_CONTROL))
                            .accessibility_label(if is_maximized {
                                ui_text(&ui_language, "Restore window")
                            } else {
                                ui_text(&ui_language, "Maximize window")
                            })
                            .tooltip(if is_maximized {
                                ui_text(&ui_language, "Restore")
                            } else {
                                ui_text(&ui_language, "Maximize")
                            })
                            .on_click(|_, window, _| window.zoom_window())
                            .into_any_element(),
                        WindowControl::Close => Button::new("window-close")
                            .icon(assets::IconName::WindowClose)
                            .ghost()
                            .small()
                            .w(px(chrome::WINDOW_CONTROL))
                            .h(px(chrome::WINDOW_CONTROL))
                            .rounded(px(crate::design::radius::WINDOW_CONTROL))
                            .accessibility_label(ui_text(&ui_language, "Close window"))
                            .tooltip(ui_text(&ui_language, "Close window"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_window(window, cx);
                            }))
                            .into_any_element(),
                    }),
            );
        let workspace_entity = cx.entity();
        let settings_tab = self.settings_tab_open.then(|| {
            let active = self.settings_tab_active;
            let select_button = Button::new("select-settings-tab")
                .label(ui_text(&ui_language, "Settings"))
                .ghost()
                .selected(active)
                .aria_selected(active)
                .accessibility_label(ui_text(&ui_language, "Settings tab"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings_tab_active = true;
                    cx.notify();
                }));
            let close_button = Button::new("close-settings-tab")
                .icon(assets::IconName::X)
                .ghost()
                .small()
                .accessibility_label(ui_text(&ui_language, "Close settings tab"))
                .tooltip(ui_text(&ui_language, "Close settings tab"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings_tab_open = false;
                    this.settings_tab_active = false;
                    cx.notify();
                }));
            tab_shell(active, cx.theme())
                .child(
                    Icon::new(assets::IconName::Cog)
                        .flex_none()
                        .small()
                        .text_color(if active {
                            cx.theme().blue
                        } else {
                            cx.theme().muted_foreground
                        }),
                )
                .child(select_button)
                .child(close_button)
                .into_any_element()
        });
        let tabs = h_flex()
            .min_w_0()
            .flex_shrink(1.)
            .w_auto()
            .items_center()
            .gap_1()
            .overflow_x_scrollbar()
            .children(self.documents.iter().enumerate().map(|(index, document)| {
                let id = document.id;
                let active = index == self.active_document
                    && self.active_request_tab.is_none()
                    && !self.settings_tab_active;
                let title = document.title.clone();
                let label = if title.chars().count() > 28 {
                    format!("{}…", title.chars().take(27).collect::<String>())
                } else {
                    title.clone()
                };
                let document_path = document.path.clone();
                let dirty_color = cx.theme().yellow;
                let tab_icon = if document.language == "json" {
                    assets::IconName::FileBraces
                } else {
                    assets::IconName::FileCode
                };
                let tab_hovered = self.hovered_document_tab == Some(id);
                let show_close = tab_hovered || active;
                let show_dirty_dot = document.dirty && !tab_hovered;
                let tab_workspace = workspace_entity.clone();
                let select_accessibility_label = if document.dirty {
                    ui_text_with(
                        &ui_language,
                        "Select {title}, unsaved changes",
                        &[("{title}", &title)],
                    )
                } else {
                    ui_text_with(&ui_language, "Select {title}", &[("{title}", &title)])
                };
                let tab_tooltip = document_path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| title.clone());
                let select_button = Button::new(format!("select-document-{id}"))
                    .label(label)
                    .ghost()
                    .selected(active)
                    .aria_selected(active)
                    .tooltip(tab_tooltip)
                    .accessibility_label(select_accessibility_label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active_document = index;
                        this.active_request_tab = None;
                        this.settings_tab_active = false;
                        this.persist_workspace();
                        cx.notify();
                    }))
                    .context_menu({
                        let workspace = workspace_entity.clone();
                        let menu_language = ui_language.clone();
                        move |menu, _, _| {
                            let close_workspace = workspace.clone();
                            let close_right_workspace = workspace.clone();
                            let copy_workspace = workspace.clone();
                            let path = document_path.clone();
                            menu.item(
                                PopupMenuItem::new(ui_text(&menu_language, "Close others"))
                                    .on_click(move |_, _, app| {
                                        let _ = close_workspace.update(app, |this, cx| {
                                            this.close_other_tabs(id, cx);
                                        });
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(ui_text(&menu_language, "Close to the right"))
                                    .on_click(move |_, _, app| {
                                        let _ = close_right_workspace.update(app, |this, cx| {
                                            this.close_tabs_to_right(id, cx);
                                        });
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(ui_text(&menu_language, "Copy file path"))
                                    .on_click(move |_, _, app| {
                                        if let Some(path) = path.as_ref() {
                                            app.write_to_clipboard(ClipboardItem::new_string(
                                                path.display().to_string(),
                                            ));
                                            let copied_path = path.display().to_string();
                                            let _ = copy_workspace.update(app, |this, cx| {
                                                this.status = ui_text_with(
                                                    &this.settings.ui_language,
                                                    "Copied {path}",
                                                    &[("{path}", &copied_path)],
                                                );
                                                cx.notify();
                                            });
                                        } else {
                                            let _ = copy_workspace.update(app, |this, cx| {
                                                this.status = ui_text(
                                                    &this.settings.ui_language,
                                                    "This document has no file path",
                                                );
                                                cx.notify();
                                            });
                                        }
                                    }),
                            )
                        }
                    });
                let close_accessibility_label = if document.dirty {
                    ui_text_with(
                        &ui_language,
                        "Close {title}, unsaved changes",
                        &[("{title}", &title)],
                    )
                } else {
                    ui_text_with(&ui_language, "Close {title}", &[("{title}", &title)])
                };
                let close_button = Button::new(format!("close-document-{id}"))
                    .icon(assets::IconName::X)
                    .ghost()
                    .small()
                    .accessibility_label(close_accessibility_label.clone())
                    .tooltip(close_accessibility_label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.active_document = index;
                        this.close_active(window, cx);
                    }));
                tab_shell(active, cx.theme())
                    .child(
                        Icon::new(tab_icon)
                            .flex_none()
                            .small()
                            .text_color(if active {
                                cx.theme().blue
                            } else {
                                cx.theme().muted_foreground
                            }),
                    )
                    .child(select_button)
                    .when(show_dirty_dot, |this| {
                        this.child(
                            div()
                                .flex_none()
                                .w(px(8.))
                                .h(px(8.))
                                .rounded_full()
                                .bg(dirty_color),
                        )
                    })
                    .when(show_close, |this| this.child(close_button))
                    .id(format!("document-tab-{id}"))
                    .on_hover(move |hovered, _, app| {
                        let _ = tab_workspace.update(app, |this, cx| {
                            this.hovered_document_tab = if *hovered {
                                Some(id)
                            } else if this.hovered_document_tab == Some(id) {
                                None
                            } else {
                                this.hovered_document_tab
                            };
                            cx.notify();
                        });
                    })
                    .into_any_element()
            }))
            .children(self.request_tabs.iter().map(|tab| {
                let tab_id = tab.id;
                let active =
                    self.active_request_tab == Some(tab_id) && !self.settings_tab_active;
                let method = tab.method.clone();
                let path = tab.operation_path.clone();
                let full_label = format!("{method} {path}");
                let select_button = Button::new(format!("select-request-tab-{tab_id}"))
                    .label(if path.chars().count() > 28 {
                        format!("{}…", path.chars().take(27).collect::<String>())
                    } else {
                        path.clone()
                    })
                    .ghost()
                    .selected(active)
                    .aria_selected(active)
                    .tooltip(full_label.clone())
                    .accessibility_label(format!(
                        "{} {full_label}",
                        ui_text(&ui_language, "Request tab")
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.activate_request_tab(tab_id, cx);
                    }));
                let close_button = Button::new(format!("close-request-tab-{tab_id}"))
                    .icon(assets::IconName::X)
                    .ghost()
                    .small()
                    .accessibility_label(ui_text(&ui_language, "Close request tab"))
                    .tooltip(ui_text(&ui_language, "Close request tab"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close_request_tab(tab_id, cx);
                    }));
                tab_shell(active, cx.theme())
                    .child(method_badge(&method, cx.theme()))
                    .child(select_button)
                    .child(close_button)
                    .into_any_element()
            }))
            .when_some(settings_tab, |this, tab| this.child(tab));
        let tabs = h_flex()
            .flex_1()
            .flex_shrink(1.)
            .min_w_0()
            .items_center()
            .gap_1()
            .child(tabs)
            .child(
                Button::new("new-document-tab")
                    .icon(assets::IconName::Plus)
                    .outline()
                    .small()
                    .accessibility_label(ui_text(&ui_language, "New document"))
                    .tooltip(ui_text(&ui_language, "New document"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.new_document(window, cx);
                    })),
            )
            .child(
                div()
                    .id("tab-area-drag-region")
                    .h_full()
                    .flex_1()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, _| {
                            this.title_bar_drag_origin = Some(event.position);
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, _| {
                        if let Some(origin) = this.title_bar_drag_origin
                            && ((event.position.x - origin.x).abs() > px(4.)
                                || (event.position.y - origin.y).abs() > px(4.))
                        {
                            this.title_bar_drag_origin = None;
                            window.start_window_move();
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| {
                        this.title_bar_drag_origin = None;
                    }))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| {
                        this.title_bar_drag_origin = None;
                    })),
            );
        let controls_on_left = self.window_controls_layout.position == WindowControlsPosition::Left;
        let (left_content, right_content) = if controls_on_left {
            (
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(window_controls)
                    .child(tabs)
                    .flex_1()
                    .min_w_0(),
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(command_palette_button)
                    .child(actions_menu)
            )
        } else {
            (
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(tabs)
                    .flex_1()
                    .min_w_0(),
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(command_palette_button)
                    .child(
                        Button::new("toggle-preview-titlebar")
                            .icon(if preview_visible {
                                assets::IconName::PanelRightClose
                            } else {
                                assets::IconName::PanelRightOpen
                            })
                            .ghost()
                            .small()
                            .accessibility_label(preview_action.clone())
                            .tooltip_with_action(
                                preview_action.clone(),
                                &TogglePreview,
                                Some(WORKSPACE_CONTEXT),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.on_toggle_preview(&TogglePreview, window, cx);
                            })),
                    )
                    .child(actions_menu)
                    .child(window_controls),
            )
        };
        let title_bar_drag_region = div()
            .id("window-titlebar-drag-region")
            .h_full()
            .flex_none()
            .w(px(chrome::DRAG_REGION))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.title_bar_drag_origin = Some(event.position);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, _| {
                if let Some(origin) = this.title_bar_drag_origin
                    && ((event.position.x - origin.x).abs() > px(4.)
                        || (event.position.y - origin.y).abs() > px(4.))
                {
                    this.title_bar_drag_origin = None;
                    window.start_window_move();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| {
                this.title_bar_drag_origin = None;
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| {
                this.title_bar_drag_origin = None;
            }));
        let tab_bar = h_flex()
            .w_full()
            .h(px(chrome::TAB_BAR))
            .items_center()
            .justify_between()
            .gap_0()
            .px_2()
            .border_b_1()
            .border_color(tab_border)
            .bg(cx.theme().tab_bar)
            .rounded_tl(window_corners.top_left)
            .rounded_tr(window_corners.top_right)
            .capture_any_mouse_down(
                cx.listener(|this, event: &MouseDownEvent, window, _| {
                    if event.button != MouseButton::Left {
                        return;
                    }
                    if event.click_count >= 2 {
                        this.title_bar_drag_origin = None;
                        window.zoom_window();
                        return;
                    }
                    // Capture phase: kit Buttons call prevent_default() on
                    // press, which suppresses bubble-phase handlers on
                    // ancestors — so the drag origin must be recorded here.
                    // Everywhere in the tab bar, including on tabs, a drag
                    // past the threshold in the move handler below moves the
                    // window. (A previous scrollbar-zone guard based on
                    // absolute y was wrong: client-decoration insets shift
                    // the tab bar down, so tab presses land below y=30.)
                    this.title_bar_drag_origin = Some(event.position);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, _| {
                if let Some(origin) = this.title_bar_drag_origin
                    && ((event.position.x - origin.x).abs() > px(4.)
                        || (event.position.y - origin.y).abs() > px(4.))
                {
                    this.title_bar_drag_origin = None;
                    window.start_window_move();
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _, _| {
                if event.button == MouseButton::Left {
                    this.title_bar_drag_origin = None;
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| {
                this.title_bar_drag_origin = None;
            }))
            .child(left_content)
            .child(title_bar_drag_region)
            .child(right_content);
        tab_bar.into_any_element()
    }
}
