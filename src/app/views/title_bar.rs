//! Application title bar: tabs, menus and window controls.

use gpui_kit::component::{button::ButtonCustomVariant, spinner::Spinner};
use unicode_width::UnicodeWidthChar as _;

use super::*;

/// Widest tab label, in display columns, before it is truncated.
const TAB_LABEL_MAX_WIDTH: usize = 28;

/// Truncates `label` to `max_width` display columns, appending an ellipsis.
/// Measures display width instead of character count so CJK titles truncate
/// at the same visual width as Latin ones.
fn truncate_tab_label(label: &str, max_width: usize) -> String {
    let width: usize = label.chars().map(|ch| ch.width().unwrap_or(0)).sum();
    if width <= max_width {
        return label.to_string();
    }
    let mut truncated = String::new();
    let mut used = 0;
    for ch in label.chars() {
        let ch_width = ch.width().unwrap_or(0);
        if used + ch_width > max_width.saturating_sub(1) {
            break;
        }
        used += ch_width;
        truncated.push(ch);
    }
    truncated.push('…');
    truncated
}

impl Workspace {
    pub(crate) fn render_title_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let menu_language = ui_language.clone();
        let compact_title_bar = window.bounds().size.width.as_f32() < breakpoint::NARROW;
        // On Windows the window buttons are native hit-test areas, so the OS
        // posts WM_CLOSE for the close button, Alt+F4 and the taskbar button.
        // Run the same unsaved-changes flow before letting the window go.
        if cfg!(target_os = "windows") && !self.windows_close_hook_installed {
            self.windows_close_hook_installed = true;
            let close_workspace = cx.entity();
            window.on_window_should_close(cx, move |window, cx| {
                close_workspace.update(cx, |this, cx| {
                    this.close_window(window, cx);
                });
                // close_window opens the confirmation dialog and calls
                // remove_window itself once there is nothing left to save.
                false
            });
        }
        let window_corners = window_corner_radii(window, cx);
        let tab_border = cx.theme().border;
        let tab_bar_color = cx.theme().tab_bar;
        let effective_window_controls = resolve_window_controls_layout(
            self.settings.window_controls_position,
            &self.window_controls_layout,
        );
        let controls_on_left = effective_window_controls.position == WindowControlsPosition::Left;
        let menu_anchor = if controls_on_left {
            Anchor::TopRight
        } else {
            Anchor::TopLeft
        };
        let actions_menu = Button::new("actions-menu")
            .icon(assets::IconName::Menu)
            .ghost()
            .tooltip(ui_text(&ui_language, "Actions"))
            .dropdown_menu_with_anchor(menu_anchor, move |menu, _, _| {
                menu.accessibility_label(ui_text(&menu_language, "Actions"))
                    .menu(
                        ui_text(&menu_language, "Quick jump"),
                        Box::new(OpenQuickJump),
                    )
                    .separator()
                    .menu(ui_text(&menu_language, "New"), Box::new(NewDocument))
                    .menu(ui_text(&menu_language, "Open"), Box::new(OpenDocument))
                    .menu(ui_text(&menu_language, "Open URL…"), Box::new(OpenUrl))
                    .menu(
                        ui_text(&menu_language, "Import cURL…"),
                        Box::new(ImportCurl),
                    )
                    .menu(
                        ui_text(&menu_language, "Load Pet Store sample"),
                        Box::new(LoadSample),
                    )
                    .separator()
                    .menu(ui_text(&menu_language, "Save"), Box::new(SaveDocument))
                    .menu(
                        ui_text(&menu_language, "Save As…"),
                        Box::new(SaveDocumentAs),
                    )
                    .menu(
                        ui_text(&menu_language, "Export JSON…"),
                        Box::new(ExportJson),
                    )
                    .menu(
                        ui_text(&menu_language, "Export YAML…"),
                        Box::new(ExportYaml),
                    )
                    .separator()
                    .menu(
                        ui_text(&menu_language, "Convert Swagger 2.0 to OpenAPI 3.0"),
                        Box::new(ConvertSwagger2),
                    )
                    .menu(
                        ui_text(&menu_language, "Bundle external $refs"),
                        Box::new(BundleExternalRefs),
                    )
                    .separator()
                    .menu(
                        ui_text(&menu_language, "Toggle Problems"),
                        Box::new(ToggleProblems),
                    )
                    .menu(
                        ui_text(&menu_language, "Toggle Theme"),
                        Box::new(ToggleTheme),
                    )
                    .separator()
                    .menu(
                        ui_text(&menu_language, "Keyboard shortcuts"),
                        Box::new(ShowShortcuts),
                    )
                    .menu(ui_text(&menu_language, "Settings"), Box::new(ShowSettings))
                    .menu(ui_text(&menu_language, "About Apiary"), Box::new(ShowAbout))
            })
            .into_any_element();
        let is_maximized = window.is_maximized();
        let window_controls = h_flex()
            .flex_none()
            .items_center()
            .gap_1()
            // Native Windows caption buttons sit edge to edge.
            .when(cfg!(target_os = "windows"), |this| this.gap_0())
            .children(effective_window_controls.order.iter().map(|control| {
                match control {
                    WindowControl::Minimize => div()
                        .window_control_area(WindowControlArea::Min)
                        .child(
                            Button::new("window-minimize")
                                .icon(assets::IconName::WindowMinimize)
                                .ghost()
                                .small()
                                .w(px(chrome::WINDOW_CONTROL_WIDTH))
                                .h(px(chrome::WINDOW_CONTROL_HEIGHT))
                                .rounded(px(crate::design::radius::WINDOW_CONTROL))
                                .accessibility_label(ui_text(&ui_language, "Minimize window"))
                                .tooltip(ui_text(&ui_language, "Minimize"))
                                .on_click(|_, window, _| window.minimize_window()),
                        )
                        .into_any_element(),
                    WindowControl::Maximize => div()
                        .window_control_area(WindowControlArea::Max)
                        .child(
                            Button::new("window-maximize")
                                .icon(if is_maximized {
                                    assets::IconName::WindowRestore
                                } else {
                                    assets::IconName::WindowMaximize
                                })
                                .ghost()
                                .small()
                                .w(px(chrome::WINDOW_CONTROL_WIDTH))
                                .h(px(chrome::WINDOW_CONTROL_HEIGHT))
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
                                .on_click(|_, window, _| window.zoom_window()),
                        )
                        .into_any_element(),
                    WindowControl::Close => {
                        // Every desktop turns the close control red on hover.
                        let close_button = Button::new("window-close")
                            .icon(assets::IconName::WindowClose)
                            .custom(
                                ButtonCustomVariant::new(cx)
                                    .foreground(cx.theme().secondary_foreground)
                                    .hover(cx.theme().red)
                                    .hover_foreground(cx.theme().danger_foreground)
                                    .active(cx.theme().danger_active),
                            )
                            .small()
                            .w(px(chrome::WINDOW_CONTROL_WIDTH))
                            .h(px(chrome::WINDOW_CONTROL_HEIGHT))
                            .rounded(px(crate::design::radius::WINDOW_CONTROL))
                            .accessibility_label(ui_text(&ui_language, "Close window"))
                            .tooltip(ui_text(&ui_language, "Close window"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                // On Windows the native hit-test path posts
                                // WM_CLOSE, handled by on_window_should_close.
                                if !cfg!(target_os = "windows") {
                                    this.close_window(window, cx);
                                }
                            }));
                        if cfg!(target_os = "windows") {
                            div()
                                .window_control_area(WindowControlArea::Close)
                                .child(close_button)
                                .into_any_element()
                        } else {
                            close_button.into_any_element()
                        }
                    }
                }
            }));
        let workspace_entity = cx.entity();
        let tab_close_on_left = resolve_tab_close_position(
            self.settings.tab_close_button_position,
            &effective_window_controls,
        ) == WindowControlsPosition::Left;
        let settings_tab = self.settings_tab_open.then(|| {
            let active = self.settings_tab_active;
            let settings_label = ui_text(&ui_language, "Settings tab");
            let select_button = Button::new("select-settings-tab")
                .label(ui_text(&ui_language, "Settings"))
                .ghost()
                .h_full()
                .tab_stop(false)
                .text_color(tab_label_color(active, cx.theme()))
                // Selection is painted by the tab shell so the pill spans the whole tab.
                .aria_selected(active)
                .accessibility_label(settings_label.clone())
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
            let settings_icon = Icon::new(assets::IconName::Cog)
                .flex_none()
                .small()
                .text_color(if active {
                    cx.theme().blue
                } else {
                    cx.theme().muted_foreground
                });
            let ring = cx.theme().ring;
            let mut shell = tab_shell(active, cx.theme())
                .id("settings-tab-shell")
                .role(Role::Tab)
                .aria_selected(active)
                .aria_label(settings_label)
                .focusable()
                .tab_stop(true)
                .focus_visible(move |style| style.border_2().border_color(ring))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if is_activation_key(event) {
                        this.settings_tab_active = true;
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, _, _, cx| {
                        this.settings_tab_open = false;
                        this.settings_tab_active = false;
                        cx.notify();
                    }),
                );
            shell = if tab_close_on_left {
                shell
                    .child(close_button)
                    .child(select_button)
                    .child(settings_icon)
            } else {
                shell
                    .child(settings_icon)
                    .child(select_button)
                    .child(close_button)
            };
            shell.into_any_element()
        });
        let tabs = h_flex()
            .id("title-bar-tabs")
            .min_w_0()
            .flex_shrink(1.)
            .w_auto()
            .items_center()
            .gap_1()
            .when(compact_title_bar, |this| this.gap_0p5())
            .role(Role::TabList)
            .pr(px(chrome::TAB_FADE))
            .overflow_x_scrollbar()
            .children(self.documents.iter().enumerate().map(|(index, document)| {
                let id = document.id;
                let active = index == self.active_document
                    && self.active_request_tab.is_none()
                    && !self.settings_tab_active;
                let title = document.title.clone();
                let label = truncate_tab_label(&title, TAB_LABEL_MAX_WIDTH);
                let document_path = document.path.clone();
                let dirty_color = cx.theme().yellow;
                let tab_icon = if document.language == "json" {
                    assets::IconName::FileBraces
                } else {
                    assets::IconName::FileCode
                };
                let tab_hovered = self.hovered_document_tab == Some(id);
                let show_close = tab_hovered || (active && !document.dirty);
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
                    .h_full()
                    .tab_stop(false)
                    .text_color(tab_label_color(active, cx.theme()))
                    // Selection is painted by the tab shell so the pill spans the whole tab.
                    .aria_selected(active)
                    .tooltip(tab_tooltip)
                    .accessibility_label(select_accessibility_label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.activate_document_tab(index, cx);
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
                                        close_workspace.update(app, |this, cx| {
                                            this.close_other_tabs(id, cx);
                                        });
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(ui_text(&menu_language, "Close to the right"))
                                    .on_click(move |_, _, app| {
                                        close_right_workspace.update(app, |this, cx| {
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
                                            copy_workspace.update(app, |this, cx| {
                                                this.status = ui_text_with(
                                                    &this.settings.ui_language,
                                                    "Copied {path}",
                                                    &[("{path}", &copied_path)],
                                                );
                                                cx.notify();
                                            });
                                        } else {
                                            copy_workspace.update(app, |this, cx| {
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
                        this.close_document_by_id(id, window, cx);
                    }));
                let trailing_slot = h_flex()
                    .flex_none()
                    .w(px(chrome::TAB_TRAILING))
                    .h(px(chrome::TAB_TRAILING))
                    .items_center()
                    .justify_center()
                    .when(show_close, |this| this.child(close_button))
                    .when(show_dirty_dot, |this| {
                        let language = ui_language.clone();
                        let dirty_tooltip = ui_text(&language, "Unsaved Changes");
                        this.child(
                            div()
                                .id(format!("document-dirty-{id}"))
                                .flex_none()
                                .w(px(chrome::TAB_DOT))
                                .h(px(chrome::TAB_DOT))
                                .rounded_full()
                                .bg(dirty_color)
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(
                                        dirty_tooltip.clone(),
                                    )
                                    .build(window, cx)
                                }),
                        )
                    });
                let doc_icon = Icon::new(tab_icon)
                    .flex_none()
                    .small()
                    .text_color(if active {
                        cx.theme().blue
                    } else {
                        cx.theme().muted_foreground
                    });
                let mut shell = tab_shell(active, cx.theme());
                shell = if tab_close_on_left {
                    shell
                        .child(trailing_slot)
                        .child(select_button)
                        .child(doc_icon)
                } else {
                    shell
                        .child(doc_icon)
                        .child(select_button)
                        .child(trailing_slot)
                };
                let ring = cx.theme().ring;
                shell
                    .id(format!("document-tab-{id}"))
                    .role(Role::Tab)
                    .aria_selected(active)
                    .aria_label(select_accessibility_label)
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |style| style.border_2().border_color(ring))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if is_activation_key(event) {
                            this.activate_document_tab(index, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, window, cx| {
                            this.close_document_by_id(id, window, cx);
                        }),
                    )
                    .on_hover(move |hovered, _, app| {
                        tab_workspace.update(app, |this, cx| {
                            let next = if *hovered {
                                Some(id)
                            } else if this.hovered_document_tab == Some(id) {
                                None
                            } else {
                                this.hovered_document_tab
                            };
                            if this.hovered_document_tab != next {
                                this.hovered_document_tab = next;
                                cx.notify();
                            }
                        });
                    })
                    .into_any_element()
            }))
            .when(!self.request_tabs.is_empty(), |this| {
                this.child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(chrome::TAB - space::SM))
                        .mx_0p5()
                        .bg(tab_border.opacity(opacity::BORDER_SUBTLE)),
                )
            })
            .children(self.request_tabs.iter().map(|tab| {
                let tab_id = tab.id;
                let active = self.active_request_tab == Some(tab_id) && !self.settings_tab_active;
                let method = tab.method.clone();
                let path = tab.operation_path.clone();
                let full_label = format!("{method} {path}");
                let in_flight = tab.active_request.is_some() || tab.sse_streaming;
                let outcome_color = if !in_flight && !tab.request_result.trim().is_empty() {
                    let (status_code, _) = response_status_and_elapsed(&tab.request_result);
                    Some(
                        status_code
                            .map(|code| status_color(code, cx.theme()))
                            .unwrap_or(cx.theme().red),
                    )
                } else {
                    None
                };
                let select_accessibility_label =
                    format!("{} {full_label}", ui_text(&ui_language, "Request tab"));
                let select_button = Button::new(format!("select-request-tab-{tab_id}"))
                    .label(truncate_tab_label(&path, TAB_LABEL_MAX_WIDTH))
                    .ghost()
                    .h_full()
                    .tab_stop(false)
                    .text_color(tab_label_color(active, cx.theme()))
                    // Selection is painted by the tab shell so the pill spans the whole tab.
                    .aria_selected(active)
                    .tooltip(full_label.clone())
                    .accessibility_label(select_accessibility_label.clone())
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
                let badge = if compact_title_bar {
                    div()
                        .flex_none()
                        .size(px(chrome::TAB_DOT))
                        .rounded_full()
                        .bg(method_color(&method, cx.theme()))
                        .into_any_element()
                } else {
                    method_badge(&method, cx.theme()).into_any_element()
                };
                let activity_indicator = if in_flight {
                    Some(
                        Spinner::new()
                            .xsmall()
                            .color(cx.theme().blue)
                            .into_any_element(),
                    )
                } else if !active {
                    outcome_color.map(|color| {
                        div()
                            .flex_none()
                            .size(px(chrome::TAB_DOT))
                            .rounded_full()
                            .bg(color)
                            .into_any_element()
                    })
                } else {
                    None
                };
                let ring = cx.theme().ring;
                let mut shell = tab_shell(active, cx.theme())
                    .id(format!("request-tab-shell-{tab_id}"))
                    .role(Role::Tab)
                    .aria_selected(active)
                    .aria_label(select_accessibility_label)
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |style| style.border_2().border_color(ring))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if is_activation_key(event) {
                            this.activate_request_tab(tab_id, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, _, cx| {
                            this.close_request_tab(tab_id, cx);
                        }),
                    );
                shell = if tab_close_on_left {
                    shell
                        .child(close_button)
                        .when_some(activity_indicator, |this, ind| this.child(ind))
                        .child(select_button)
                        .child(badge)
                } else {
                    shell
                        .child(badge)
                        .when_some(activity_indicator, |this, ind| this.child(ind))
                        .child(select_button)
                        .child(close_button)
                };
                shell.into_any_element()
            }))
            .when_some(settings_tab, |this, tab| this.child(tab));
        let total_open_tabs =
            self.documents.len() + self.request_tabs.len() + usize::from(self.settings_tab_open);
        let tab_switcher_docs: Vec<(usize, String, bool)> = self
            .documents
            .iter()
            .enumerate()
            .map(|(index, doc)| (index, doc.title.clone(), doc.dirty))
            .collect();
        let tab_switcher_reqs: Vec<(u64, String)> = self
            .request_tabs
            .iter()
            .map(|tab| (tab.id, format!("{} {}", tab.method, tab.operation_path)))
            .collect();
        let tab_switcher_has_settings = self.settings_tab_open;
        let tab_switcher = (total_open_tabs >= 2).then(|| {
            let workspace = workspace_entity.clone();
            let switcher_language = ui_language.clone();
            Button::new("open-tabs-switcher")
                .icon(assets::IconName::ChevronDown)
                .ghost()
                .small()
                .accessibility_label(ui_text(&ui_language, "All open tabs"))
                .tooltip(ui_text(&ui_language, "All open tabs"))
                .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                    menu = menu.accessibility_label(ui_text(&switcher_language, "All open tabs"));
                    for (index, title, dirty) in &tab_switcher_docs {
                        let idx = *index;
                        let ws = workspace.clone();
                        let label = if *dirty {
                            format!("{title} •")
                        } else {
                            title.clone()
                        };
                        menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, app| {
                            ws.update(app, |this, cx| {
                                this.active_document = idx;
                                this.active_request_tab = None;
                                this.settings_tab_active = false;
                                this.persist_workspace();
                                cx.notify();
                            });
                        }));
                    }
                    if !tab_switcher_reqs.is_empty() {
                        menu = menu.separator();
                        for (tab_id, label) in &tab_switcher_reqs {
                            let id = *tab_id;
                            let ws = workspace.clone();
                            menu = menu.item(PopupMenuItem::new(label.clone()).on_click(
                                move |_, _, app| {
                                    ws.update(app, |this, cx| {
                                        this.activate_request_tab(id, cx);
                                    });
                                },
                            ));
                        }
                    }
                    if tab_switcher_has_settings {
                        let ws = workspace.clone();
                        menu = menu.separator().item(
                            PopupMenuItem::new(ui_text(&switcher_language, "Settings")).on_click(
                                move |_, _, app| {
                                    ws.update(app, |this, cx| {
                                        this.settings_tab_active = true;
                                        cx.notify();
                                    });
                                },
                            ),
                        );
                    }
                    menu
                })
        });
        // Secondary title-bar actions stay ghost so the tab pills and window
        // controls are the only surfaces in the strip.
        let tabs = h_flex()
            .flex_1()
            .flex_shrink(1.)
            .min_w_0()
            .h_full()
            .items_center()
            .gap_1()
            .when(compact_title_bar, |this| this.gap_0p5())
            .child(tabs)
            // Fades tabs clipped by horizontal scrolling. The strip reserves
            // the same width as trailing padding, so it stays invisible when
            // everything fits or the list is scrolled to the end.
            .child(
                div()
                    .flex_none()
                    .h_full()
                    .w(px(chrome::TAB_FADE))
                    .ml(px(-chrome::TAB_FADE))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(tab_bar_color.opacity(0.), 0.),
                        linear_color_stop(tab_bar_color, 1.),
                    )),
            )
            .child(
                Button::new("new-document-tab")
                    .icon(assets::IconName::Plus)
                    .ghost()
                    .small()
                    .accessibility_label(ui_text(&ui_language, "New document"))
                    .tooltip(ui_text(&ui_language, "New document"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.new_document(window, cx);
                    })),
            )
            .when_some(tab_switcher, |this, switcher| this.child(switcher))
            .child(
                div()
                    .id("tab-area-drag-region")
                    .window_control_area(WindowControlArea::Drag)
                    .h_full()
                    .flex_1(),
            );
        let quick_jump_shortcut = if cfg!(target_os = "macos") {
            "⌘K"
        } else {
            "Ctrl+K"
        };
        let quick_jump_trigger = {
            let label = ui_text(&ui_language, "Quick jump");
            let tooltip = format!("{label} ({quick_jump_shortcut})");
            let mut btn = Button::new("title-bar-quick-jump")
                .icon(assets::IconName::Search)
                .ghost()
                .small()
                .accessibility_label(tooltip.clone())
                .tooltip(tooltip)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.on_open_quick_jump(&OpenQuickJump, window, cx);
                }));
            if !compact_title_bar {
                btn = btn.child(Kbd::label(quick_jump_shortcut));
            }
            btn.into_any_element()
        };
        let (left_content, right_content) = if controls_on_left {
            (
                h_flex()
                    .h_full()
                    .items_center()
                    .gap_1()
                    .child(window_controls)
                    .child(tabs)
                    .flex_1()
                    .min_w_0(),
                h_flex()
                    .h_full()
                    .items_center()
                    .gap_1()
                    .child(quick_jump_trigger)
                    .child(actions_menu),
            )
        } else {
            (
                h_flex()
                    .h_full()
                    .items_center()
                    .gap_1()
                    .child(actions_menu)
                    .child(tabs)
                    .flex_1()
                    .min_w_0(),
                h_flex()
                    .h_full()
                    .items_center()
                    .gap_1()
                    .child(quick_jump_trigger)
                    .child(window_controls),
            )
        };
        // The actions cluster keeps its size; the tabs give up width first.
        let right_content = right_content.flex_none();
        // Dedicated drag space between the tab strip and the actions cluster:
        // it takes up to `DRAG_REGION` when there is room and collapses before
        // the tabs do on narrow windows.
        let title_bar_drag_region = div()
            .id("window-titlebar-drag-region")
            .window_control_area(WindowControlArea::Drag)
            .h_full()
            .flex_1()
            .min_w_0()
            .max_w(px(chrome::DRAG_REGION));
        let tab_bar = h_flex()
            .id("window-title-bar")
            .w_full()
            .h(px(chrome::TAB_BAR))
            .items_center()
            .justify_between()
            .gap_0()
            .px_2()
            // Native Windows caption buttons sit flush against the window edge.
            .when(cfg!(target_os = "windows"), |this| {
                if controls_on_left {
                    this.pl_0()
                } else {
                    this.pr_0()
                }
            })
            .border_b_1()
            .border_color(tab_border)
            .bg(cx.theme().tab_bar)
            .rounded_tl(window_corners.top_left)
            .rounded_tr(window_corners.top_right)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, _| {
                    if window.default_prevented() {
                        this.title_bar_drag_origin = None;
                        return;
                    }
                    if event.click_count >= 2 {
                        this.title_bar_drag_origin = None;
                        window.zoom_window();
                        return;
                    }
                    this.title_bar_drag_origin = Some(event.position);
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, _| {
                this.title_bar_drag_origin = None;
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, _| {
                if event.pressed_button != Some(MouseButton::Left) {
                    this.title_bar_drag_origin = None;
                    return;
                }
                if let Some(origin) = this.title_bar_drag_origin
                    && ((event.position.x - origin.x).abs() > px(chrome::DRAG_THRESHOLD)
                        || (event.position.y - origin.y).abs() > px(chrome::DRAG_THRESHOLD))
                {
                    this.title_bar_drag_origin = None;
                    window.start_window_move();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.title_bar_drag_origin = None;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.title_bar_drag_origin = None;
                }),
            )
            .child(left_content)
            .child(title_bar_drag_region)
            .child(right_content);
        tab_bar.into_any_element()
    }

    /// Selects a document tab, clearing the other tab contexts.
    fn activate_document_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_document = index;
        self.active_request_tab = None;
        self.settings_tab_active = false;
        self.status.clear();
        self.persist_workspace();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::truncate_tab_label;

    #[test]
    fn truncates_tab_labels_by_display_width() {
        assert_eq!(truncate_tab_label("Pet Store", 28), "Pet Store");
        assert_eq!(truncate_tab_label("abcdefghijkl", 5), "abcd…");
        // Wide characters take two columns, so fewer of them fit.
        assert_eq!(truncate_tab_label("日本語のタイトル", 8), "日本語…");
    }
}
