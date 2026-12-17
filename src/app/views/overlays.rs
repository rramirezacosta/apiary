//! Keyboard-shortcuts and Quick Jump overlays.

use super::*;

#[derive(Clone, Debug)]
enum QuickJumpAction {
    Operation {
        document_id: u64,
        index: usize,
        method: String,
        path: String,
    },
    Schema {
        document_id: u64,
        name: String,
    },
    DocumentTab(usize),
    RequestTab(u64),
    Command(&'static str),
}

#[derive(Clone, Debug)]
struct QuickJumpItem {
    group: &'static str,
    badge: Option<String>,
    title: String,
    subtitle: Option<String>,
    shortcut: Option<String>,
    action: QuickJumpAction,
}

fn fuzzy_matches(query: &str, haystack: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let haystack_lower = haystack.to_lowercase();
    if haystack_lower.contains(query) {
        return true;
    }
    let mut chars = haystack_lower.chars();
    for needle in query.chars() {
        if needle.is_whitespace() {
            continue;
        }
        if !chars.any(|ch| ch == needle) {
            return false;
        }
    }
    true
}

impl Workspace {
    fn quick_jump_items(&self, query: &str) -> Vec<QuickJumpItem> {
        let ui_language = &self.settings.ui_language;
        let modifier_label = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        let q = query.trim().to_lowercase();
        let mut items = Vec::new();

        if let Some(document) = self.active() {
            let doc_id = document.id;
            for (index, op) in document.operations.iter().enumerate() {
                let search_text = format!(
                    "{} {} {} {} {}",
                    op.method, op.path, op.summary, op.tag, op.operation_id
                );
                if fuzzy_matches(&q, &search_text) {
                    items.push(QuickJumpItem {
                        group: "Endpoints",
                        badge: Some(op.method.clone()),
                        title: op.path.clone(),
                        subtitle: if op.summary.is_empty() {
                            Some(op.tag.clone())
                        } else {
                            Some(op.summary.clone())
                        },
                        shortcut: None,
                        action: QuickJumpAction::Operation {
                            document_id: doc_id,
                            index,
                            method: op.method.clone(),
                            path: op.path.clone(),
                        },
                    });
                }
            }
            if let Some(api_info) = document.api_info.as_ref() {
                for (name, _) in &api_info.schemas {
                    if fuzzy_matches(&q, name) {
                        items.push(QuickJumpItem {
                            group: "Schemas",
                            badge: None,
                            title: name.clone(),
                            subtitle: Some(format!("#/components/schemas/{name}")),
                            shortcut: None,
                            action: QuickJumpAction::Schema {
                                document_id: doc_id,
                                name: name.clone(),
                            },
                        });
                    }
                }
            }
        }

        for (index, doc) in self.documents.iter().enumerate() {
            if fuzzy_matches(&q, &doc.title) {
                items.push(QuickJumpItem {
                    group: "Open tabs",
                    badge: Some(doc.language.to_uppercase()),
                    title: doc.title.clone(),
                    subtitle: doc
                        .path
                        .as_ref()
                        .map(|path| path.display().to_string()),
                    shortcut: None,
                    action: QuickJumpAction::DocumentTab(index),
                });
            }
        }
        for tab in &self.request_tabs {
            let search_text = format!("{} {} {}", tab.method, tab.operation_path, tab.summary);
            if fuzzy_matches(&q, &search_text) {
                items.push(QuickJumpItem {
                    group: "Open tabs",
                    badge: Some(tab.method.clone()),
                    title: tab.operation_path.clone(),
                    subtitle: Some(ui_text(ui_language, "Request tab")),
                    shortcut: None,
                    action: QuickJumpAction::RequestTab(tab.id),
                });
            }
        }

        let commands: &[(&'static str, &'static str, Option<&'static str>)] = &[
            ("new", "New document", Some(shortcut_key::NEW_DOCUMENT)),
            ("open", "Open file", Some(shortcut_key::OPEN_FILE)),
            ("open-url", "Open URL…", None),
            ("save", "Save", Some(shortcut_key::SAVE)),
            ("save-as", "Save as", Some(shortcut_key::SAVE_AS)),
            ("format", "Format document", Some(shortcut_key::FORMAT)),
            ("validate", "Validate API", Some(shortcut_key::VALIDATE)),
            ("validate-remote", "Validate with remote references…", None),
            ("convert-json", "Convert to JSON", None),
            ("convert-yaml", "Convert to YAML", None),
            ("search", "Search document", Some(shortcut_key::SEARCH)),
            ("toggle-preview", "Toggle preview", Some(shortcut_key::TOGGLE_PREVIEW)),
            ("toggle-problems", "Toggle Problems", None),
            ("toggle-follow", "Follow editor cursor", None),
            ("toggle-vim", "Vim mode", None),
            ("settings", "Settings", None),
            ("shortcuts", "Keyboard shortcuts", None),
            ("sample", "Load Pet Store sample", None),
        ];
        for (id, label, key) in commands {
            let localized = ui_text(ui_language, label);
            if fuzzy_matches(&q, &localized) || fuzzy_matches(&q, label) {
                items.push(QuickJumpItem {
                    group: "Commands",
                    badge: None,
                    title: localized,
                    subtitle: None,
                    shortcut: key.map(|k| format!("{modifier_label}{}", shortcut_display(k))),
                    action: QuickJumpAction::Command(id),
                });
            }
        }

        items.truncate(40);
        items
    }

    fn execute_quick_jump_action(
        &mut self,
        action: QuickJumpAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.quick_jump_open = false;
        match action {
            QuickJumpAction::Operation {
                document_id,
                index,
                method,
                path,
            } => {
                self.active_request_tab = None;
                self.settings_tab_active = false;
                self.welcome_screen = false;
                self.navigate_to_referring_operation(document_id, index, window, cx);
                self.jump_to_operation_source(document_id, &method, &path, window, cx);
            }
            QuickJumpAction::Schema { document_id, name } => {
                self.active_request_tab = None;
                self.settings_tab_active = false;
                self.welcome_screen = false;
                self.navigate_to_schema_definition(document_id, name.clone(), window, cx);
                self.jump_to_schema_source(document_id, &name, window, cx);
            }
            QuickJumpAction::DocumentTab(index) => {
                if index < self.documents.len() {
                    self.active_document = index;
                    self.active_request_tab = None;
                    self.settings_tab_active = false;
                    self.welcome_screen = false;
                    self.persist_workspace();
                }
            }
            QuickJumpAction::RequestTab(tab_id) => {
                self.activate_request_tab(tab_id, cx);
            }
            QuickJumpAction::Command(command) => match command {
                "new" => self.on_new(&NewDocument, window, cx),
                "open" => self.on_open(&OpenDocument, window, cx),
                "open-url" => self.on_open_url(&OpenUrl, window, cx),
                "save" => self.on_save(&SaveDocument, window, cx),
                "save-as" => self.on_save_as(&SaveDocumentAs, window, cx),
                "format" => self.on_format(&FormatDocument, window, cx),
                "validate" => self.on_validate_document(&ValidateDocument, window, cx),
                "validate-remote" => self.on_validate_remote_refs(&ValidateRemoteRefs, window, cx),
                "convert-json" => self.on_convert_json(&ConvertToJson, window, cx),
                "convert-yaml" => self.on_convert_yaml(&ConvertToYaml, window, cx),
                "search" => self.on_search_document(&SearchDocument, window, cx),
                "toggle-preview" => self.on_toggle_preview(&TogglePreview, window, cx),
                "toggle-problems" => self.on_toggle_problems(&ToggleProblems, window, cx),
                "toggle-follow" => {
                    self.follow_cursor = !self.follow_cursor;
                    self.last_followed_line = None;
                    self.status = ui_text(
                        &self.settings.ui_language,
                        if self.follow_cursor {
                            "Preview now follows editor cursor"
                        } else {
                            "Preview no longer follows editor cursor"
                        },
                    );
                }
                "toggle-vim" => self.on_toggle_vim_mode(window, cx),
                "settings" => self.on_show_settings(&ShowSettings, window, cx),
                "shortcuts" => self.on_show_shortcuts(&ShowShortcuts, window, cx),
                "sample" => self.on_load_sample(&LoadSample, window, cx),
                _ => {}
            },
        }
        cx.notify();
    }

    pub(crate) fn render_quick_jump_overlay(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.quick_jump_open {
            return div().into_any_element();
        }
        let ui_language = self.settings.ui_language.clone();
        let query = self.quick_jump_input.read(cx).value().to_string();
        let items = self.quick_jump_items(&query);
        let item_count = items.len();
        if item_count == 0 {
            self.quick_jump_selected = 0;
        } else if self.quick_jump_selected >= item_count {
            self.quick_jump_selected = item_count - 1;
        }
        let selected_index = self.quick_jump_selected;
        let theme = cx.theme();
        let border = theme.border;
        let muted = theme.muted;
        let muted_foreground = theme.muted_foreground;
        let list_hover = theme.list_hover;
        let accent = theme.blue;
        let radius = theme.radius;
        let mono_font = theme.mono_font_family.clone();

        let key_items = items.clone();
        let mut list = v_flex().w_full().gap_0p5();
        if items.is_empty() {
            list = list.child(empty_state(
                assets::IconName::Search,
                ui_text(&ui_language, "No matching items"),
                ui_text(&ui_language, "Try searching for an endpoint path, schema name, tab, or command."),
                Vec::new(),
                theme,
            ));
        } else {
            let mut current_group: Option<&'static str> = None;
            for (index, item) in items.into_iter().enumerate() {
                if current_group != Some(item.group) {
                    current_group = Some(item.group);
                    list = list.child(
                        div()
                            .w_full()
                            .px_2()
                            .pt_2()
                            .pb_1()
                            .child(micro_label(ui_text(&ui_language, item.group), muted_foreground)),
                    );
                }
                let is_selected = index == selected_index;
                let action = item.action.clone();
                let badge = item.badge.clone();
                let subtitle = item.subtitle.clone();
                let shortcut = item.shortcut.clone();
                let workspace_hover = cx.entity();
                list = list.child(
                    h_flex()
                        .id(format!("quick-jump-item-{index}"))
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_2p5()
                        .py_1p5()
                        .rounded(radius)
                        .cursor_pointer()
                        .role(Role::ListBoxOption)
                        .aria_selected(is_selected)
                        .bg(if is_selected { list_hover } else { gpui::transparent_black() })
                        .when(is_selected, |this| {
                            this.border_l_2().border_color(accent)
                        })
                        .hover(move |this| this.bg(list_hover))
                        .on_hover(move |hovered, _, app| {
                            if *hovered {
                                let _ = workspace_hover.update(app, |this, cx| {
                                    if this.quick_jump_selected != index {
                                        this.quick_jump_selected = index;
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.execute_quick_jump_action(action.clone(), window, cx);
                        }))
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .when_some(badge, |this, badge_label| {
                                    this.child(method_badge(&badge_label, theme).min_w(px(48.)))
                                })
                                .child(
                                    div()
                                        .flex_none()
                                        .max_w(px(260.))
                                        .truncate()
                                        .text_sm()
                                        .font_weight(if is_selected {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .when(item.group == "Endpoints" || item.group == "Schemas", |this| {
                                            this.font_family(mono_font.clone())
                                        })
                                        .child(item.title),
                                )
                                .when_some(subtitle, |this, sub| {
                                    this.child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(sub),
                                    )
                                }),
                        )
                        .when_some(shortcut, |this, sc| {
                            this.child(div().flex_none().child(Kbd::label(sc)))
                        }),
                );
            }
        }

        v_flex()
            .id("quick-jump-overlay")
            .w(px(overlay::WIDTH))
            .max_w(px(overlay::WIDTH))
            .max_h(px(overlay::MAX_HEIGHT))
            .overflow_hidden()
            .gap_2()
            .p_3()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(border)
            .bg(theme.background)
            .shadow_xl()
            .role(Role::Dialog)
            .aria_label(ui_text(&ui_language, "Quick jump"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "down" => {
                        if !key_items.is_empty() {
                            this.quick_jump_selected = (this.quick_jump_selected + 1) % key_items.len();
                            cx.notify();
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                    "up" => {
                        if !key_items.is_empty() {
                            this.quick_jump_selected = if this.quick_jump_selected == 0 {
                                key_items.len() - 1
                            } else {
                                this.quick_jump_selected - 1
                            };
                            cx.notify();
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                    "enter" => {
                        if let Some(item) = key_items.get(this.quick_jump_selected).cloned() {
                            this.execute_quick_jump_action(item.action, window, cx);
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                    "escape" | "esc" => {
                        this.quick_jump_open = false;
                        cx.notify();
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        Input::new(&self.quick_jump_input)
                            .flex_1()
                            .aria_label(ui_text(&ui_language, "Quick jump")),
                    )
                    .child(
                        Button::new("close-quick-jump")
                            .icon(assets::IconName::Close)
                            .ghost()
                            .small()
                            .accessibility_label(ui_text(&ui_language, "Close"))
                            .tooltip(ui_text(&ui_language, "Close"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.quick_jump_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .max_h(px(360.))
                    .overflow_y_scrollbar()
                    .child(list),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py_1()
                    .rounded(radius)
                    .bg(muted)
                    .text_xs()
                    .text_color(muted_foreground)
                    .child(ui_text(&ui_language, "↑↓ Navigate · Enter Open · Esc Close")),
            )
            .into_any_element()
    }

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
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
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
