//! Editor pane content: document toolbar and editor.

use super::*;
use crate::app::documents::{save_button_state, SaveButtonState};
use crate::app::settings::{accumulate_zoom_scroll_delta, step_editor_font_size};
use gpui_kit::component::button::DropdownButton;

/// Renders a code `Editor` under an optional separate editor theme (and/or
/// Vim's hidden native caret) without mutating the rest of the interface.
///
/// `gpui-component`'s `Editor` projects `cx.theme()` onto `EditorState` during
/// its own `RenderOnce::render` pass (inside `request_layout`, after
/// `Workspace::render` has returned). Scoping the global `Theme` around the
/// wrapped editor's layout, prepaint and paint phases ensures the editor's
/// background, gutter, selection, diagnostics, caret and syntax highlighting
/// all honor the chosen editor theme.
pub(super) struct ThemedEditor {
    inner: AnyElement,
    scoped_theme: Option<Theme>,
    ctrl_scroll_workspace: Option<Entity<Workspace>>,
}

impl ThemedEditor {
    pub(super) fn new(
        inner: impl IntoElement,
        editor_preset: Option<ThemePreset>,
        vim_hide_caret: bool,
        cx: &App,
    ) -> Self {
        let scoped_theme = if editor_preset.is_some() || vim_hide_caret {
            let base = Theme::global(cx);
            let mut scoped = base.clone();
            if let Some(preset) = editor_preset {
                let config = preset.config();
                scoped.apply_config(&config);
                scoped.font_family = base.font_family.clone();
                scoped.mono_font_family = base.mono_font_family.clone();
                scoped.window_radius = base.window_radius;
            }
            if vim_hide_caret {
                // Alpha 0.001 survives the theme's "unset" fallback while
                // hiding the native 1 px bar so Vim paints the only cursor.
                scoped.caret = scoped.foreground.opacity(0.001);
            }
            Some(scoped)
        } else {
            None
        };
        Self {
            inner: inner.into_any_element(),
            scoped_theme,
            ctrl_scroll_workspace: None,
        }
    }

    pub(super) fn with_ctrl_scroll_zoom(mut self, workspace: Entity<Workspace>) -> Self {
        self.ctrl_scroll_workspace = Some(workspace);
        self
    }
}

impl Element for ThemedEditor {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let inner = &mut self.inner;
        let layout_id = if let Some(scoped) = self.scoped_theme.as_ref() {
            let saved = Theme::global(cx).clone();
            *Theme::global_mut(cx) = scoped.clone();
            Theme::sync_base(cx);
            let id = inner.request_layout(window, cx);
            *Theme::global_mut(cx) = saved;
            Theme::sync_base(cx);
            id
        } else {
            inner.request_layout(window, cx)
        };
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let inner = &mut self.inner;
        if let Some(scoped) = self.scoped_theme.as_ref() {
            let saved = Theme::global(cx).clone();
            *Theme::global_mut(cx) = scoped.clone();
            Theme::sync_base(cx);
            inner.prepaint(window, cx);
            *Theme::global_mut(cx) = saved;
            Theme::sync_base(cx);
        } else {
            inner.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(workspace) = self.ctrl_scroll_workspace.clone() {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && bounds.contains(&event.position)
                    && event.modifiers.control
                    && !event.modifiers.alt
                {
                    let _ = workspace.update(cx, |this, cx| {
                        this.on_editor_scroll_wheel(event, window, cx);
                    });
                    cx.stop_propagation();
                }
            });
        }
        let inner = &mut self.inner;
        if let Some(scoped) = self.scoped_theme.as_ref() {
            let saved = Theme::global(cx).clone();
            *Theme::global_mut(cx) = scoped.clone();
            Theme::sync_base(cx);
            inner.paint(window, cx);
            *Theme::global_mut(cx) = saved;
            Theme::sync_base(cx);
        } else {
            inner.paint(window, cx);
        }
    }
}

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
    pub(super) fn on_editor_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !event.modifiers.control || event.modifiers.alt {
            self.editor_zoom_scroll_accum = 0.0;
            return;
        }
        let step = accumulate_zoom_scroll_delta(
            &mut self.editor_zoom_scroll_accum,
            event.delta,
            event.touch_phase,
        );
        if step != 0 {
            let next = step_editor_font_size(self.settings.editor_font_size, step > 0);
            self.apply_editor_font_size(next, false, window, cx);
        }
        cx.stop_propagation();
    }

    pub(crate) fn render_editor_content(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui_language = self.settings.ui_language.clone();
        let workspace_entity = cx.entity();
        let (editor, editor_readonly) = self
            .active()
            .map(|document| (document.editor.clone(), document.reflected))
            .expect("workspace always has at least one document");
        let vim_summary = self
            .settings
            .vim_mode
            .then(|| self.active().map(|document| document.vim_engine.summary()))
            .flatten();
        let vim_bell = self
            .vim_bell_until
            .is_some_and(|deadline| Instant::now() < deadline);
        // Code surfaces may use a separate editor theme; the Vim cursor uses
        // its foreground so it stays visible on either background.
        let editor_highlight = self.editor_highlight_theme(cx);
        let vim_cursor_layer = vim_summary.and_then(|summary| {
            let state = editor.read(cx);
            let text = state.value().to_string();
            let span = vim_engine::cursor_span(&text, summary.cursor_offset);
            let bounds = state.range_to_bounds(&span)?;
            let focused = state.focus_handle(cx).is_focused(window);
            // Block insert replicates the typed text on every row of the
            // block; paint the replica cursors too.
            let replicas: Vec<Bounds<Pixels>> = if summary.insert {
                self.active()
                    .and_then(|document| document.vim_block_insert.as_ref())
                    .map(|block| {
                        block
                            .offsets
                            .iter()
                            .filter_map(|offset| {
                                state.range_to_bounds(&vim_engine::cursor_span(&text, *offset))
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            Some((bounds, summary.cursor_style, summary.visual, focused, replicas))
        });
        let vim_cursor_layer =
            vim_cursor_layer.map(|(cursor_bounds, style, visual, focused, replicas)| {
                let minimum_block_width = px(self.settings.editor_font_size as f32 * 0.6);
                let theme = cx.theme();
                let cursor_ink = editor_highlight
                    .style
                    .editor_foreground
                    .unwrap_or(theme.foreground);
                let (fill_color, border_color) = if vim_bell {
                    (theme.red.opacity(0.35), theme.red)
                } else if visual {
                    (theme.blue.opacity(0.22), theme.blue)
                } else {
                    (cursor_ink.opacity(0.18), cursor_ink)
                };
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
                        match style {
                            vim_engine::VimCursorStyle::Block if focused => {
                                window.paint_quad(fill(bounds, fill_color));
                                window.paint_quad(outline(
                                    bounds,
                                    border_color,
                                    BorderStyle::Solid,
                                ));
                            }
                            vim_engine::VimCursorStyle::Block => {
                                // Unfocused editors get a hollow cursor.
                                window.paint_quad(outline(
                                    bounds,
                                    border_color,
                                    BorderStyle::Solid,
                                ));
                            }
                            vim_engine::VimCursorStyle::Underline if focused => {
                                let thickness = px(2.);
                                let underline = Bounds::new(
                                    bounds.origin
                                        + point(px(0.), bounds.size.height - thickness),
                                    size(bounds.size.width, thickness),
                                );
                                window.paint_quad(fill(underline, border_color));
                            }
                            vim_engine::VimCursorStyle::Bar if focused => {
                                let bar = Bounds::new(
                                    bounds.origin,
                                    size(px(2.), bounds.size.height),
                                );
                                window.paint_quad(fill(bar, border_color));
                            }
                            vim_engine::VimCursorStyle::Underline
                            | vim_engine::VimCursorStyle::Bar => {}
                        }
                        // Replica cursors of a block insert: hollow blocks so
                        // the text under them stays readable.
                        for cursor in &replicas {
                            let bounds = Bounds::new(
                                cursor.origin,
                                size(
                                    cursor.size.width.max(minimum_block_width),
                                    cursor.size.height,
                                ),
                            );
                            window.paint_quad(fill(bounds, fill_color));
                            window.paint_quad(outline(
                                bounds,
                                border_color,
                                BorderStyle::Solid,
                            ));
                        }
                    },
                )
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .left_0()
            });
        let vim_search_layer = {
            let hlsearch = self
                .active()
                .is_some_and(|document| document.vim_options.hlsearch);
            let (matches, current) = if self.settings.vim_mode && hlsearch {
                self.active()
                    .map(|document| {
                        (
                            document.vim_search_matches.clone(),
                            document.vim_search_current.clone(),
                        )
                    })
                    .unwrap_or_default()
            } else {
                (Vec::new(), None)
            };
            if matches.is_empty() && current.is_none() {
                None
            } else {
                let state = editor.read(cx);
                let theme = cx.theme();
                let mut highlighted: Vec<(Bounds<Pixels>, Hsla)> = Vec::new();
                for range in matches.iter().take(200) {
                    if let Some(bounds) = state.range_to_bounds(range) {
                        highlighted.push((bounds, theme.blue.opacity(0.16)));
                    }
                }
                if let Some(range) = current {
                    if let Some(bounds) = state.range_to_bounds(&range) {
                        highlighted.push((bounds, theme.yellow.opacity(0.35)));
                    }
                }
                (!highlighted.is_empty()).then(|| {
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            for (bounds, color) in &highlighted {
                                window.paint_quad(fill(*bounds, *color));
                            }
                        },
                    )
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom_0()
                    .left_0()
                })
            }
        };
        let editor_preset = ThemePreset::from_id(&self.settings.editor_theme_preset);
        let editor_element = ThemedEditor::new(
            Editor::new(&editor)
                .text_size(px(self.settings.editor_font_size as f32))
                .line_height(px(
                    self.settings.editor_font_size as f32
                        * self.settings.editor_line_spacing_percent as f32
                        / 100.,
                ))
                .aria_label(ui_text(&ui_language, "Document editor"))
                .readonly(editor_readonly)
                .size_full(),
            editor_preset,
            self.settings.vim_mode,
            cx,
        )
        .with_ctrl_scroll_zoom(workspace_entity.clone())
        .into_any_element();
        let narrow_window = window.bounds().size.width.as_f32() < breakpoint::NARROW;
        let preview_visible = is_preview_visible(
            self.pane_layout,
            self.settings.show_preview,
            self.welcome_screen,
            narrow_window,
        );
        let measured_editor_width = self
            .workspace_main_state
            .read(cx)
            .sizes()
            .first()
            .map(|size| size.as_f32())
            .filter(|width| *width > 0.);
        let editor_width = measured_editor_width.unwrap_or_else(|| {
            window.bounds().size.width.as_f32()
                - if preview_visible {
                    self.settings.preview_width
                } else {
                    0.
                }
        });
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
            self.render_welcome_screen(window, cx)
        } else {
            let (save_label, save_tooltip) = match save_state {
                SaveButtonState::Saved => (
                    ui_text(&ui_language, "Saved"),
                    ui_text(&ui_language, "No unsaved changes"),
                ),
                SaveButtonState::Dirty => (
                    ui_text(&ui_language, "Save"),
                    ui_text(&ui_language, "Save API document"),
                ),
                SaveButtonState::Actionable => (
                    ui_text(&ui_language, "Save As…"),
                    ui_text(&ui_language, "Save API document"),
                ),
            };
            let save_button = toolbar_button(
                "editor-save",
                if save_state == SaveButtonState::Saved {
                    assets::IconName::Check
                } else {
                    assets::IconName::Save
                },
                save_label.clone(),
                show_labels
                    || (save_state == SaveButtonState::Dirty && !overflow_editor_toolbar),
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
                    )
                    .tooltip_with_action(
                        ui_text(&ui_language, "Undo"),
                        &Undo,
                        Some(WORKSPACE_CONTEXT),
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
                    )
                    .tooltip_with_action(
                        ui_text(&ui_language, "Redo"),
                        &Redo,
                        Some(WORKSPACE_CONTEXT),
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
            .text_color(validation.color)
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
                    .dropdown_menu_with_anchor(Anchor::TopLeft, {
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
                    .dropdown_menu_with_anchor(Anchor::TopLeft, {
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
                controls = controls
                    .child(format_button)
                    .child(validate_control)
                    .child(search_button);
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
            let cursor_breadcrumb = self.active().map(|document| {
                let editor_state = document.editor.read(cx);
                let cursor_line = editor_state.cursor_position().line as usize;
                (
                    find_symbol_at_line_with_locations(
                        &editor_state.value(),
                        cursor_line,
                        &document.spec_locations,
                    ),
                    document.title.clone(),
                )
            });
            let breadcrumb_bar = cursor_breadcrumb.map(|(symbol, document_title)| {
                let (badge, trail) = match symbol {
                    Some(OpenApiSymbolAtLine::Operation { method, path }) => (
                        Some(method_badge(&method, cx.theme())),
                        vec!["paths".to_string(), path],
                    ),
                    Some(OpenApiSymbolAtLine::Schema { name }) => (
                        None,
                        vec!["components".to_string(), "schemas".to_string(), name],
                    ),
                    // Not on a symbol: keep the row (and its height) stable and
                    // fall back to the document title.
                    None => (None, vec![document_title]),
                };
                let mono_font = cx.theme().mono_font_family.clone();
                let muted_foreground = cx.theme().muted_foreground;
                let foreground = cx.theme().foreground;
                let border = cx.theme().border;
                let bg = cx.theme().background;
                let hover_bg = cx.theme().list_hover;
                let ws = workspace_entity.clone();
                let segment_count = trail.len();
                let mut trail_row = h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .font_family(mono_font)
                    .text_xs();
                for (index, segment) in trail.into_iter().enumerate() {
                    if index > 0 {
                        trail_row = trail_row.child(
                            div()
                                .flex_none()
                                .text_color(muted_foreground)
                                .child("›"),
                        );
                    }
                    let is_last = index + 1 == segment_count;
                    trail_row = trail_row.child(
                        div()
                            .when(is_last, |this| this.flex_1().min_w_0().truncate())
                            .when(!is_last, |this| this.flex_none())
                            .text_color(if is_last {
                                foreground
                            } else {
                                muted_foreground
                            })
                            .child(segment),
                    );
                }
                clickable_row(
                    "editor-breadcrumb-bar",
                    ui_text(&ui_language, "Quick jump"),
                    cx.theme(),
                    Some(hover_bg),
                    move |window, cx| {
                        let _ = ws.update(cx, |this, cx| {
                            this.on_open_quick_jump(&OpenQuickJump, window, cx);
                        });
                    },
                )
                .w_full()
                .flex_none()
                .h(px(chrome::BREADCRUMB))
                .items_center()
                .gap_1p5()
                .px(px(space::MD))
                .border_b_1()
                .border_color(border.opacity(opacity::BORDER_SUBTLE))
                .bg(bg)
                .when_some(badge, |this, b| this.child(b))
                .child(trail_row)
            });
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
                        .border_color(cx.theme().border.opacity(opacity::BORDER_SUBTLE))
                        .bg(cx.theme().muted)
                        .role(Role::Toolbar)
                        .aria_label(ui_text(&ui_language, "Document actions"))
                        .child(controls)
                        .child(div().flex_1().min_w_0())
                        .when(!narrow_window, |this| this.child(preview_toggle)),
                )
                .when_some(breadcrumb_bar, |this, bar| this.child(bar))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .capture_key_down(cx.listener(Self::on_editor_key_down))
                        .capture_action(cx.listener(Self::on_vim_arrow_left))
                        .capture_action(cx.listener(Self::on_vim_arrow_right))
                        .capture_action(cx.listener(Self::on_vim_arrow_up))
                        .capture_action(cx.listener(Self::on_vim_arrow_down))
                        .capture_action(cx.listener(Self::on_vim_enter))
                        .capture_action(cx.listener(Self::on_vim_backspace))
                        .capture_action(cx.listener(Self::on_vim_delete))
                        .capture_action(cx.listener(Self::on_vim_home))
                        .capture_action(cx.listener(Self::on_vim_end))
                        .capture_action(cx.listener(Self::on_vim_page_up))
                        .capture_action(cx.listener(Self::on_vim_page_down))
                        .capture_action(cx.listener(Self::on_vim_tab))
                        .capture_action(cx.listener(Self::on_vim_shift_tab))
                        .capture_any_mouse_down(cx.listener(Self::on_editor_mouse_down))
                        .on_mouse_move(cx.listener(Self::on_editor_mouse_move))
                        .child(
                            div()
                                .relative()
                                .size_full()
                                .child(editor_element)
                                .when_some(vim_search_layer, |this, search| this.child(search))
                                .when_some(vim_cursor_layer, |this, cursor| this.child(cursor)),
                        ),
                )
                .into_any_element()
        }
    }
}
