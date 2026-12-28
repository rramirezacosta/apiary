//! Vim key handling for the document editor, backed by `vimcore`.
//!
//! The engine itself lives in [`super::vim_engine`]; this module owns the
//! GPUI glue: reading the editor state, routing keystrokes, and mirroring the
//! engine's text/cursor/selection back into the editor.

use super::vim_engine::{self, VimModeSummary, VimVisualKind};
use super::*;
use gpui_kit::base::input::InputHitArea;

#[derive(Clone, Copy)]
enum VimArrow {
    Left,
    Right,
    Up,
    Down,
}

impl VimArrow {
    /// Named key for modes that own the arrow itself (the `:`/`/` prompt).
    fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        }
    }

    /// The `hjkl` spelling of the same motion, so Normal/Visual arrows follow
    /// the user's mappings, counts and operators exactly like a typed motion.
    fn motion_key(self) -> &'static str {
        match self {
            Self::Left => "h",
            Self::Right => "l",
            Self::Up => "k",
            Self::Down => "j",
        }
    }
}

/// Key spelling to feed the engine for an arrow. The command line owns its
/// arrows (they move the prompt cursor); every other non-insert mode spells
/// them as `hjkl` so they behave exactly like the typed motion.
fn arrow_key_for_mode(arrow: VimArrow, command_line: bool) -> &'static str {
    if command_line {
        arrow.key()
    } else {
        arrow.motion_key()
    }
}

impl Workspace {
    pub(super) fn vim_editor_context(
        &self,
        cx: &Context<Self>,
    ) -> Option<(Entity<EditorState>, String, usize)> {
        self.active().map(|document| {
            let editor = document.editor.clone();
            let state = editor.read(cx);
            let text = state.value().to_string();
            let cursor_offset = vim_engine::position_to_byte_offset(&text, state.cursor_position());
            (editor, text, cursor_offset)
        })
    }

    pub(super) fn on_editor_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.vim_mode {
            return;
        }
        // Leave keys alone when an inline child (such as the Find & Replace
        // search bar) owns keyboard focus rather than the code editor itself.
        if window.focused(cx).is_some() && !self.vim_editor_focused(window, cx) {
            return;
        }
        // Let the platform IME own keys while it is composing: the engine
        // must not see half-composed text or the marked range breaks.
        if self.vim_ime_composing(cx) {
            return;
        }
        if matches!(event.keystroke.key.as_str(), "escape" | "esc") {
            // Escape has one owner: an open overlay first, then Vim mode.
            // Consuming it here keeps the editor from also blurring or
            // clearing its selection on the same key.
            if self.quick_jump_open {
                self.quick_jump_open = false;
                cx.notify();
            } else if self.shortcuts_open {
                self.shortcuts_open = false;
                cx.notify();
            } else {
                self.on_vim_escape(window, cx);
            }
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        self.vimcore_key_down(&event.keystroke, window, cx);
    }

    pub(super) fn on_vim_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.vim_mode {
            return;
        }
        let escape = Keystroke {
            key: "escape".to_string(),
            ..Default::default()
        };
        self.vimcore_key_down(&escape, window, cx);
    }

    /// True while the platform IME is composing text in the active editor.
    fn vim_ime_composing(&self, cx: &App) -> bool {
        self.active()
            .is_some_and(|document| document.editor.read(cx).is_composing())
    }

    /// True when the active document's code editor itself owns keyboard focus
    /// (as opposed to an inline child like the Find & Replace search bar).
    fn vim_editor_focused(&self, window: &Window, cx: &App) -> bool {
        self.active()
            .is_some_and(|document| document.editor.read(cx).focus_handle(cx).is_focused(window))
    }

    // Plain arrows and editing/navigation keys that `gpui-base`'s `Input`
    // keymap binds are captured before the host editor can run its own action
    // handlers (which would otherwise consume Enter/Backspace/etc. before
    // `capture_key_down` runs). In Normal/Visual arrows are spelled as `hjkl`
    // so mappings, counts and operators behave exactly as if typed; the
    // command line keeps named keys for its own prompt; insert and replace
    // stay native, and the engine resyncs on the next key.

    pub(super) fn on_vim_arrow_left(
        &mut self,
        _: &MoveLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_arrow(VimArrow::Left, window, cx);
    }

    pub(super) fn on_vim_arrow_right(
        &mut self,
        _: &MoveRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_arrow(VimArrow::Right, window, cx);
    }

    pub(super) fn on_vim_arrow_up(
        &mut self,
        _: &MoveUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_arrow(VimArrow::Up, window, cx);
    }

    pub(super) fn on_vim_arrow_down(
        &mut self,
        _: &MoveDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_arrow(VimArrow::Down, window, cx);
    }

    fn on_vim_arrow(&mut self, arrow: VimArrow, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.vim_mode
            || self.vim_ime_composing(cx)
            || !self.vim_editor_focused(window, cx)
        {
            return;
        }
        let Some(document) = self.active() else {
            return;
        };
        let summary = document.vim_engine.summary();
        if summary.insert || summary.replace {
            // Insert/replace arrows are plain caret movement: leave them to
            // the host editor.
            return;
        }
        let key = arrow_key_for_mode(arrow, summary.command_line.is_some());
        let keystroke = Keystroke {
            key: key.to_string(),
            ..Default::default()
        };
        self.vimcore_key_down(&keystroke, window, cx);
        // The host binding that produced this action must not also move the
        // native caret: the engine is the only cursor owner in Vim mode.
        cx.stop_propagation();
    }

    pub(super) fn on_vim_enter(
        &mut self,
        action: &Enter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action.secondary {
            return;
        }
        self.on_vim_named_action("enter", false, window, cx);
    }

    pub(super) fn on_vim_backspace(
        &mut self,
        _: &Backspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_named_action("backspace", false, window, cx);
    }

    pub(super) fn on_vim_delete(
        &mut self,
        _: &Delete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_named_action("delete", false, window, cx);
    }

    pub(super) fn on_vim_home(
        &mut self,
        _: &MoveHome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_named_action("home", false, window, cx);
    }

    pub(super) fn on_vim_end(&mut self, _: &MoveEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.on_vim_named_action("end", false, window, cx);
    }

    pub(super) fn on_vim_page_up(
        &mut self,
        _: &MovePageUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_named_action("pageup", false, window, cx);
    }

    pub(super) fn on_vim_page_down(
        &mut self,
        _: &MovePageDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_named_action("pagedown", false, window, cx);
    }

    pub(super) fn on_vim_tab(
        &mut self,
        _: &IndentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_named_action("tab", false, window, cx);
    }

    pub(super) fn on_vim_shift_tab(
        &mut self,
        _: &OutdentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_named_action("tab", true, window, cx);
    }

    fn on_vim_named_action(
        &mut self,
        key: &'static str,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.vim_mode
            || self.vim_ime_composing(cx)
            || !self.vim_editor_focused(window, cx)
        {
            return;
        }
        let Some(document) = self.active() else {
            return;
        };
        let summary = document.vim_engine.summary();
        if summary.insert || summary.replace {
            return;
        }
        let keystroke = Keystroke {
            key: key.to_string(),
            modifiers: Modifiers {
                shift,
                ..Default::default()
            },
            ..Default::default()
        };
        self.vimcore_key_down(&keystroke, window, cx);
        cx.stop_propagation();
    }

    /// Mouse clicks in normal/visual modes are Vim motions: sync or extend
    /// the engine, then mirror the result. Insert mode keeps native mouse
    /// behaviour.
    pub(super) fn on_editor_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.vim_mode || event.button != MouseButton::Left {
            return;
        }
        if self.active().is_some_and(|document| {
            let summary = document.vim_engine.summary();
            summary.insert || summary.command_line.is_some()
        }) {
            return;
        }
        let Some((editor, text, _)) = self.vim_editor_context(cx) else {
            return;
        };
        let Some(offset) =
            editor
                .read(cx)
                .hit_test(event.position)
                .and_then(|hit| match hit.area {
                    InputHitArea::Text { offset, .. } => Some(offset),
                    _ => None,
                })
        else {
            return;
        };
        self.sync_vim_mouse(&editor, &text, offset, event.click_count, window, cx);
        cx.stop_propagation();
    }

    /// Dragging extends an active visual selection.
    pub(super) fn on_editor_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.vim_mode
            || event.pressed_button != Some(MouseButton::Left)
            || !self
                .active()
                .is_some_and(|document| document.vim_engine.summary().visual)
        {
            return;
        }
        let Some((editor, text, _)) = self.vim_editor_context(cx) else {
            return;
        };
        let Some(offset) =
            editor
                .read(cx)
                .hit_test(event.position)
                .and_then(|hit| match hit.area {
                    InputHitArea::Text { offset, .. } => Some(offset),
                    _ => None,
                })
        else {
            return;
        };
        self.sync_vim_mouse(&editor, &text, offset, 0, window, cx);
        cx.stop_propagation();
    }

    fn sync_vim_mouse(
        &mut self,
        editor: &Entity<EditorState>,
        text: &str,
        offset: usize,
        click_count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_vim_timeout();
        let (summary, visual, visual_range) = {
            let Some(engine) = self.active_mut().map(|document| &mut document.vim_engine) else {
                return;
            };
            engine.drop_pending_prefix();
            if engine.summary().visual {
                engine.extend_visual_to(text, offset);
            } else if click_count >= 2 {
                // Vim's double/triple click enters visual mode on the word
                // or line instead of only moving the cursor.
                engine.select_visual(text, offset, click_count >= 3);
            } else {
                engine.sync_cursor(text, offset);
            }
            (
                engine.summary(),
                engine.visual_state(),
                engine.visual_range(text),
            )
        };
        let position = vim_engine::byte_offset_to_position(text, summary.cursor_offset);
        let selection =
            vim_editor_selection(text, &summary, visual, visual_range, summary.cursor_offset);
        editor.update(cx, |state, cx| {
            state.set_cursor_position(position, window, cx);
            match &selection {
                Some(VimEditorSelection::Single { range, reversed }) => {
                    state.set_selected_range_with_direction(range.clone(), *reversed, cx);
                }
                Some(VimEditorSelection::Multiple { selections }) => {
                    let scroll = state.scroll_y_f64();
                    state.set_selections(selections.clone(), cx);
                    state.set_scroll_y_f64(scroll, cx);
                }
                None => {}
            }
        });
        cx.notify();
    }

    /// Feed the key through the engine, then mirror its text, cursor and
    /// selection back into the editor.
    fn vimcore_key_down(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_vim_timeout();
        self.vim_message = None;
        let Some((editor, text, cursor_offset)) = self.vim_editor_context(cx) else {
            return;
        };
        let Some(key) = vim_engine::keystroke_to_key(keystroke) else {
            // A key the engine cannot name still ends a pending mapping:
            // keeping it would leave the next key waiting on a dead prefix.
            if let Some(document) = self.active_mut() {
                document.vim_engine.drop_pending_prefix();
            }
            return;
        };
        let fallback_line_height = self.settings.editor_font_size as f32
            * self.settings.editor_line_spacing_percent as f32
            / 100.0;
        let (viewport, columns) = {
            let state = editor.read(cx);
            (vim_viewport(state), self.vim_columns(state))
        };
        // Rows covered by a blockwise visual selection: kept across the key
        // so entering insert (`I`/`A`/`c`) can paint a cursor per row.
        let block_rows = self.active().and_then(|document| {
            let summary = document.vim_engine.summary();
            if !summary.visual {
                return None;
            }
            let visual = document.vim_engine.visual_state()?;
            if visual.kind != VimVisualKind::Block {
                return None;
            }
            let first = vim_engine::line_index_of(&text, visual.anchor.min(visual.cursor));
            let last = vim_engine::line_index_of(&text, visual.anchor.max(visual.cursor));
            Some((first..=last).collect::<Vec<_>>())
        });
        let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
        let vim_owns_ctrl = self.settings.vim_owns_ctrl_keys;
        let buffer_name = self
            .active()
            .map(|document| match &document.path {
                Some(path) => path.display().to_string(),
                None => document.title.clone(),
            })
            .unwrap_or_default();

        let (outcome, visual_was_active) = {
            let Some(document) = self.active_mut() else {
                return;
            };
            let (undo_hints, redo_hints) = document.vim_undo.cursor_hints();
            let engine = &mut document.vim_engine;
            engine.set_viewport(Some(viewport));
            engine.set_columns(columns);
            engine.set_clipboard_read(clipboard);
            engine.set_buffer_name(buffer_name);
            engine.set_history_hints(undo_hints, redo_hints, engine.summary().cursor_offset);
            if vim_engine::insert_mode_chord_passthrough(
                engine.summary().insert,
                keystroke,
                vim_owns_ctrl,
            ) {
                // Insert-mode chords that keep their GUI meaning (clipboard,
                // undo, platform shortcuts) stay with the editor.
                engine.drop_pending_prefix();
                return;
            }
            engine.prepare_key(&text, cursor_offset);
            let visual_was_active = engine.summary().visual;
            let typed = vim_engine::host_text_for_key(&key);
            let mut outcome = engine.handle_key(&text, key);
            if !outcome.consumed && outcome.summary.insert {
                // The engine declined a printable (or Enter) in insert/replace
                // mode: place it through the engine so replace-mode overwrite,
                // the insert-session replica and `.` repeat stay correct, and
                // consume it so the editor does not insert it twice.
                if let Some(typed) = typed {
                    outcome = engine.insert_text(&outcome.text, &typed);
                }
            }
            (outcome, visual_was_active)
        };

        self.apply_vim_outcome(
            editor,
            &text,
            visual_was_active,
            outcome,
            block_rows,
            fallback_line_height,
            window,
            cx,
            true,
        );
        self.schedule_vim_timeout(cx);
    }

    /// Mirror an engine outcome into the editor and the workspace UI. Shared
    /// by real keypresses and by ambiguous-mapping timeouts.
    #[allow(clippy::too_many_arguments)]
    fn apply_vim_outcome(
        &mut self,
        editor: Entity<EditorState>,
        input_text: &str,
        visual_was_active: bool,
        mut outcome: vim_engine::VimKeyOutcome,
        block_rows: Option<Vec<usize>>,
        fallback_line_height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        from_key: bool,
    ) {
        let changed =
            if let Some((range, replacement)) = vim_engine::text_diff(input_text, &outcome.text) {
                editor.update(cx, |state, cx| {
                    state.set_selected_range(range, cx);
                    state.replace(replacement, window, cx);
                });
                true
            } else {
                false
            };
        let position = vim_engine::byte_offset_to_position(&outcome.text, outcome.cursor_offset);
        let selection = editor_selection_after_vim_key(visual_was_active, &outcome);
        editor.update(cx, |state, cx| {
            state.set_cursor_position(position, window, cx);
            match &selection {
                Some(VimEditorSelection::Single { range, reversed }) => {
                    state.set_selected_range_with_direction(range.clone(), *reversed, cx);
                }
                Some(VimEditorSelection::Multiple { selections }) => {
                    let scroll = state.scroll_y_f64();
                    state.set_selections(selections.clone(), cx);
                    // Extra selections each scroll into view; keep the
                    // viewport where the Vim command left it.
                    state.set_scroll_y_f64(scroll, cx);
                }
                None => {}
            }
        });
        if let Some(text) = outcome.effects.clipboard_write.take() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }

        // Undo bookkeeping over the editor's native history: every Vim group
        // becomes one stack entry holding the number of native undo steps it
        // produced.
        if let Some(document) = self.active_mut() {
            if let Some(cursor) = outcome.effects.undo_group_start {
                document.vim_undo.begin(cursor, input_text);
            }
            if changed {
                document
                    .vim_undo
                    .record_edit(input_text, &outcome.text, outcome.cursor_offset);
            }
            if let Some(cursor) = outcome.effects.undo_group_end {
                document.vim_undo.finish(cursor, &outcome.text);
            }
        }
        let undo = outcome.effects.undo_requests;
        let redo = outcome.effects.redo_requests;
        if undo > 0 || redo > 0 {
            let mut steps: Vec<(bool, usize)> = Vec::new();
            if let Some(document) = self.active_mut() {
                let mut validate = true;
                for _ in 0..undo {
                    match document.vim_undo.pop_undo(input_text, validate) {
                        Some(group) => {
                            steps.push((true, group.steps));
                            validate = false;
                        }
                        None => steps.push((true, 1)),
                    }
                }
                for _ in 0..redo {
                    match document.vim_undo.pop_redo(input_text, validate) {
                        Some(group) => {
                            steps.push((false, group.steps));
                            validate = false;
                        }
                        None => steps.push((false, 1)),
                    }
                }
            }
            for (is_undo, count) in steps {
                for _ in 0..count {
                    if is_undo {
                        window.dispatch_action(Box::new(Undo), cx);
                    } else {
                        window.dispatch_action(Box::new(Redo), cx);
                    }
                }
            }
            // The editor's history restored text and cursor: re-seed the
            // engine so its next command starts from the restored state.
            // (The native actions are deferred, so this also runs on the next
            // key through `prepare_key`.)
            if let Some((_, text, offset)) = self.vim_editor_context(cx)
                && let Some(document) = self.active_mut()
            {
                document.vim_engine.sync_cursor(&text, offset);
                outcome.summary = document.vim_engine.summary();
            }
        }
        Self::apply_vimcore_scroll(&editor, &outcome, fallback_line_height, cx);
        self.apply_vim_options(&editor, &outcome.summary, window, cx);
        self.track_vim_block_insert(block_rows, &outcome);
        if let Some(message) = outcome.effects.status_message.take() {
            self.show_vim_message(message, cx);
        }
        if outcome.effects.search_changed
            && let Some(document) = self.active_mut()
        {
            document.vim_search_matches = outcome.effects.search_matches.clone();
            document.vim_search_current = outcome.effects.current_search.clone();
        }
        if outcome.effects.bell {
            self.flash_vim_bell(cx);
        }
        if let Some((id, strict)) = outcome.effects.host_action.take() {
            self.dispatch_vim_host_action(&id, strict, window, cx);
        }
        if from_key && outcome.consumed {
            window.prevent_default();
            cx.stop_propagation();
        }
        if from_key {
            cx.notify();
        }

        // Ex host commands run last: `:q` may drop the document this key was
        // aimed at.
        let mut save_ok = true;
        if outcome.effects.save_requests > 0 {
            save_ok = self.save_active(window, cx);
        }
        if outcome.effects.close_requests > 0 && save_ok {
            self.close_active(window, cx);
        }
        if let Some(forward) = outcome.effects.buffer_cycle {
            self.cycle_active_document(forward, window, cx);
        }
        if let Some(jump) = outcome.effects.buffer_jump {
            let index = match jump {
                vim_engine::BufferJump::First => 0,
                vim_engine::BufferJump::Last => self.documents.len().saturating_sub(1),
            };
            self.focus_document(index, window, cx);
        }
    }

    /// Mirror `:set` options into the editor and the HUD state.
    fn apply_vim_options(
        &mut self,
        editor: &Entity<EditorState>,
        summary: &VimModeSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = summary.options;
        let number_changed = self
            .active()
            .is_some_and(|document| document.vim_options.number != options.number);
        if number_changed {
            editor.update(cx, |state, cx| {
                state.set_line_number(options.number, window, cx);
            });
        }
        if let Some(document) = self.active_mut() {
            document.vim_options = options;
        }
    }

    /// Track the rows of a block-insert session so the editor can paint one
    /// cursor per row while the engine replicates the typed text.
    fn track_vim_block_insert(
        &mut self,
        block_rows: Option<Vec<usize>>,
        outcome: &vim_engine::VimKeyOutcome,
    ) {
        let tab_width = outcome.summary.options.tabstop;
        let Some(document) = self.active_mut() else {
            return;
        };
        if !outcome.summary.insert {
            document.vim_block_insert = None;
            return;
        }
        if let Some(rows) = block_rows {
            document.vim_block_insert = Some(VimBlockInsert {
                rows,
                anchor_column: vim_engine::virtual_column(
                    &outcome.text,
                    outcome.cursor_offset,
                    tab_width,
                ),
                offsets: Vec::new(),
            });
        }
        if let Some(block) = document.vim_block_insert.as_mut() {
            let cursor_column =
                vim_engine::virtual_column(&outcome.text, outcome.cursor_offset, tab_width);
            let typed = cursor_column.saturating_sub(block.anchor_column);
            block.offsets = vim_engine::block_insert_cursor_offsets(
                &outcome.text,
                &block.rows,
                block.anchor_column,
                typed,
                tab_width,
            );
        }
    }

    /// Dispatch an IdeaVim-style `:action {id}` to the matching workspace
    /// action. Ids are matched case- and punctuation-insensitively
    /// (`FormatDocument`, `format-document`, `formatdocument`).
    fn dispatch_vim_host_action(
        &mut self,
        id: &str,
        strict: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let normalized: String = id
            .chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .map(|character| character.to_ascii_lowercase())
            .collect();
        match normalized.as_str() {
            "newdocument" | "new" => self.on_new(&NewDocument, window, cx),
            "opendocument" | "open" => self.on_open(&OpenDocument, window, cx),
            "savedocument" | "save" | "write" => self.on_save(&SaveDocument, window, cx),
            "savedocumentas" | "saveas" => self.on_save_as(&SaveDocumentAs, window, cx),
            "closedocument" | "close" => self.on_close(&CloseDocument, window, cx),
            "formatdocument" | "format" => self.on_format(&FormatDocument, window, cx),
            "validatedocument" | "validate" => {
                self.on_validate_document(&ValidateDocument, window, cx)
            }
            "validateremoterefs" | "validateremote" => {
                self.on_validate_remote_refs(&ValidateRemoteRefs, window, cx)
            }
            "searchdocument" | "search" => self.on_search_document(&SearchDocument, window, cx),
            "togglepreview" | "preview" => self.on_toggle_preview(&TogglePreview, window, cx),
            "toggleproblems" | "problems" => self.on_toggle_problems(&ToggleProblems, window, cx),
            "togglelinenumbers" | "linenumbers" => self.on_toggle_line_numbers(window, cx),
            "togglevimmode" | "vim" => self.on_toggle_vim_mode(window, cx),
            "showsettings" | "settings" | "opensettings" => {
                self.on_show_settings(&ShowSettings, window, cx)
            }
            "showshortcuts" | "shortcuts" => self.on_show_shortcuts(&ShowShortcuts, window, cx),
            "showabout" | "about" => self.on_about(&ShowAbout, window, cx),
            "loadsample" | "sample" => self.on_load_sample(&LoadSample, window, cx),
            "exportjson" => self.on_export_json(&ExportJson, window, cx),
            "exportyaml" => self.on_export_yaml(&ExportYaml, window, cx),
            "converttojson" => self.on_convert_json(&ConvertToJson, window, cx),
            "converttoyaml" => self.on_convert_yaml(&ConvertToYaml, window, cx),
            _ => {
                if strict {
                    self.show_vim_message(format!("Unknown action: {id}"), cx);
                }
            }
        }
    }

    /// Show a Vim status message (command-line errors, substitution counts)
    /// with a timeout instead of leaving it in the status bar forever.
    fn show_vim_message(&mut self, message: String, cx: &mut Context<Self>) {
        let is_error = message
            .strip_prefix('E')
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
        self.vim_message = Some(VimMessage {
            text: message,
            is_error,
            until: Instant::now() + VIM_MESSAGE_LIFETIME,
        });
        let timer = cx.background_executor().timer(VIM_MESSAGE_LIFETIME);
        cx.spawn(async move |workspace, cx| {
            timer.await;
            let _ = workspace.update(cx, |workspace, cx| {
                if workspace
                    .vim_message
                    .as_ref()
                    .is_some_and(|message| message.until <= Instant::now())
                {
                    workspace.vim_message = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn flash_vim_bell(&mut self, cx: &mut Context<Self>) {
        let flash = Duration::from_millis(180);
        self.vim_bell_until = Some(Instant::now() + flash);
        let timer = cx.background_executor().timer(flash);
        cx.spawn(async move |workspace, cx| {
            timer.await;
            let _ = workspace.update(cx, |workspace, cx| {
                if workspace
                    .vim_bell_until
                    .is_some_and(|deadline| deadline <= Instant::now())
                {
                    workspace.vim_bell_until = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Bottom prompt row for the Vim command line (`:`/`/`/`?`) or the last
    /// Vim message.
    pub(super) fn render_vim_command_line(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.settings.vim_mode
            || self.welcome_screen
            || self.settings_tab_active
            || self.active_request_tab.is_some()
            || self.pane_layout == PaneLayout::Preview
        {
            return None;
        }
        let summary = self
            .active()
            .map(|document| document.vim_engine.summary())?;
        let theme = cx.theme();
        let (text, cursor, is_prompt, is_error) = match &summary.command_line {
            Some(line) => (
                line.clone(),
                summary.command_line_cursor.unwrap_or(line.len()),
                true,
                false,
            ),
            None => {
                let message = self.vim_message.as_ref()?;
                if message.until <= Instant::now() {
                    return None;
                }
                (message.text.clone(), usize::MAX, false, message.is_error)
            }
        };
        let mut cursor = cursor.min(text.len());
        while cursor > 0 && !text.is_char_boundary(cursor) {
            cursor -= 1;
        }
        let (before, after) = text.split_at(cursor);
        let prompt_color = if is_error {
            theme.red
        } else if text.starts_with('/') || text.starts_with('?') {
            theme.yellow
        } else {
            theme.foreground
        };
        Some(
            h_flex()
                .id("vim-command-line")
                .w_full()
                .h(px(chrome::STATUS_BAR))
                .flex_none()
                .items_center()
                .px_3()
                .gap_0p5()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.muted)
                .font_family(theme.mono_font_family.clone())
                .text_sm()
                .text_color(prompt_color)
                .child(div().flex_none().child(before.to_string()))
                .when(is_prompt, |this| {
                    this.child(div().flex_none().w(px(8.)).h(px(16.)).bg(prompt_color))
                })
                .child(div().flex_none().child(after.to_string()))
                .into_any_element(),
        )
    }

    pub(super) fn cancel_vim_timeout(&mut self) {
        self.vim_timeout_generation = self.vim_timeout_generation.wrapping_add(1);
        self.vim_timeout_due = false;
    }

    fn schedule_vim_timeout(&mut self, cx: &mut Context<Self>) {
        if !self.settings.vim_mode
            || !self
                .active()
                .is_some_and(|document| document.vim_engine.has_pending_prefix())
        {
            return;
        }
        self.vim_timeout_generation = self.vim_timeout_generation.wrapping_add(1);
        let generation = self.vim_timeout_generation;
        let timeout = Duration::from_millis(self.settings.vim_timeout_ms.clamp(100, 5000));
        let timer = cx.background_executor().timer(timeout);
        cx.spawn(async move |workspace, cx| {
            timer.await;
            let _ = workspace.update(cx, |workspace, cx| {
                if workspace.vim_timeout_generation == generation {
                    workspace.vim_timeout_due = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn handle_vim_timeout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.vim_mode {
            return;
        }
        let Some((editor, text, _)) = self.vim_editor_context(cx) else {
            return;
        };
        let fallback_line_height = self.settings.editor_font_size as f32
            * self.settings.editor_line_spacing_percent as f32
            / 100.0;
        let (viewport, columns) = {
            let state = editor.read(cx);
            (
                self.vim_viewport(state, fallback_line_height),
                self.vim_columns(state),
            )
        };
        let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
        let buffer_name = self
            .active()
            .map(|document| match &document.path {
                Some(path) => path.display().to_string(),
                None => document.title.clone(),
            })
            .unwrap_or_default();
        let (outcome, visual_was_active) = {
            let Some(document) = self.active_mut() else {
                return;
            };
            let (undo_hints, redo_hints) = document.vim_undo.cursor_hints();
            let engine = &mut document.vim_engine;
            if !engine.has_pending_prefix() {
                return;
            }
            engine.set_viewport(Some(viewport));
            engine.set_columns(columns);
            engine.set_clipboard_read(clipboard);
            engine.set_buffer_name(buffer_name);
            engine.set_history_hints(undo_hints, redo_hints, engine.summary().cursor_offset);
            let visual_was_active = engine.summary().visual;
            (engine.pending_timeout(&text), visual_was_active)
        };
        self.apply_vim_outcome(
            editor,
            &text,
            visual_was_active,
            outcome,
            None,
            fallback_line_height,
            window,
            cx,
            false,
        );
    }

    /// Text width in display columns, from the laid-out editor.
    fn vim_columns(&self, state: &EditorState) -> usize {
        let text_width = (state.input_bounds().size.width - state.line_number_width())
            .max(px(0.))
            .as_f32();
        let char_width = (self.settings.editor_font_size as f32 * 0.6).max(1.0);
        ((text_width / char_width).floor() as usize).max(20)
    }

    fn cycle_active_document(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.documents.len();
        if count <= 1 {
            return;
        }
        let index = if forward {
            (self.active_document + 1) % count
        } else {
            (self.active_document + count - 1) % count
        };
        self.focus_document(index, window, cx);
    }

    fn focus_document(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.documents.len() || index == self.active_document {
            return;
        }
        self.cancel_vim_timeout();
        if let Some(document) = self.active_mut() {
            document.vim_engine.drop_pending_prefix();
        }
        self.active_document = index;
        self.welcome_screen = false;
        let title = self
            .active()
            .map(|document| document.title.clone())
            .unwrap_or_default();
        if let Some(document) = self.active() {
            document.editor.update(cx, |state, cx| {
                state.focus(window, cx);
            });
        }
        self.status = title;
        cx.notify();
    }

    fn apply_vimcore_scroll(
        editor: &Entity<EditorState>,
        outcome: &vim_engine::VimKeyOutcome,
        fallback_line_height: f32,
        cx: &mut Context<Self>,
    ) {
        if outcome.effects.scroll_lines.is_none() && outcome.effects.scroll_to_line.is_none() {
            return;
        }
        editor.update(cx, |state, cx| {
            let line_height = state
                .line_height()
                .map(|height| height.as_f32())
                .unwrap_or(fallback_line_height)
                .max(1.0) as f64;
            let viewport = state.input_bounds().size.height.as_f32() as f64;
            let current = state.scroll_y_f64();
            let mut scroll = current;
            if let Some(delta) = outcome.effects.scroll_lines {
                scroll -= delta as f64 * line_height;
            }
            if let Some((line, anchor)) = outcome.effects.scroll_to_line {
                // Display rows are uniformly `line_height` tall, so the row's
                // viewport-relative top is just its display row plus the
                // (negative) scroll offset. This also works for rows outside
                // the current viewport, unlike `row_bounds`.
                let display_map = state.display_map();
                let row_top =
                    display_map.buffer_line_to_display_row(line) as f64 * line_height + scroll;
                let row_height = display_map
                    .visible_wrap_row_count_for_buffer_line(line)
                    .max(1) as f64
                    * line_height;
                scroll = scroll_target(scroll, row_top, row_height, viewport, anchor);
            }
            let max_scroll = (state.content_height_f64() - viewport).max(0.);
            scroll = scroll.clamp(-max_scroll, 0.);
            if (scroll - current).abs() > 0.01 {
                state.set_scroll_y_f64(scroll, cx);
            }
        });
    }
}

/// Inclusive buffer-line viewport from the editor's laid-out display rows.
/// Soft wrap and folds mean display rows are not buffer lines, so the
/// mapping goes through the display map.
fn vim_viewport(state: &EditorState) -> (usize, usize) {
    let display_map = state.display_map();
    match state.visible_row_range() {
        Some(rows) if !rows.is_empty() => {
            let first = display_map.display_row_to_buffer_line(rows.start);
            let last = display_map.display_row_to_buffer_line(rows.end.saturating_sub(1));
            (first, last.max(first))
        }
        _ => (0, display_map.buffer_line_count().saturating_sub(1)),
    }
}

/// New vertical scroll offset (negative, GPUI convention) that places a row
/// at the requested anchor. `row_top` is the row's top relative to the
/// viewport under `scroll`.
fn scroll_target(
    scroll: f64,
    row_top: f64,
    row_height: f64,
    viewport: f64,
    anchor: vim_engine::ScrollAnchor,
) -> f64 {
    use vim_engine::ScrollAnchor;
    match anchor {
        ScrollAnchor::Top => scroll - row_top,
        ScrollAnchor::Center => scroll - row_top + (viewport - row_height) / 2.,
        ScrollAnchor::Bottom => scroll - row_top + viewport - row_height,
        ScrollAnchor::Cursor => {
            if row_top < 0. {
                scroll - row_top
            } else if row_top + row_height > viewport {
                scroll - (row_top + row_height - viewport)
            } else {
                scroll
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum VimEditorSelection {
    Single {
        range: std::ops::Range<usize>,
        reversed: bool,
    },
    Multiple {
        selections: Vec<(std::ops::Range<usize>, bool)>,
    },
}

fn vim_editor_selection(
    text: &str,
    summary: &VimModeSummary,
    visual: Option<vim_engine::VimVisualState>,
    visual_range: Option<std::ops::Range<usize>>,
    cursor_offset: usize,
) -> Option<VimEditorSelection> {
    if !summary.visual {
        return None;
    }
    let visual = visual?;
    match visual.kind {
        VimVisualKind::Block => {
            let tab_width = summary.options.tabstop;
            let ranges =
                vim_engine::block_visual_ranges(text, visual.anchor, visual.cursor, tab_width);
            if ranges.is_empty() {
                return None;
            }
            let anchor_line = vim_engine::line_index_of(text, visual.anchor);
            let cursor_line = vim_engine::line_index_of(text, visual.cursor);
            let first_line = anchor_line.min(cursor_line);
            let active = (cursor_line - first_line).min(ranges.len() - 1);
            let reversed =
                vim_engine::block_cursor_reversed(text, visual.anchor, visual.cursor, tab_width);
            let mut selections = Vec::with_capacity(ranges.len());
            selections.push((ranges[active].clone(), reversed));
            for (index, range) in ranges.iter().enumerate() {
                if index != active {
                    selections.push((range.clone(), false));
                }
            }
            if selections.len() == 1 {
                let (range, reversed) = selections.pop().expect("one selection");
                Some(VimEditorSelection::Single { range, reversed })
            } else {
                Some(VimEditorSelection::Multiple { selections })
            }
        }
        VimVisualKind::Char | VimVisualKind::Line => Some(VimEditorSelection::Single {
            range: visual_range.unwrap_or(cursor_offset..cursor_offset),
            reversed: visual.cursor < visual.anchor,
        }),
    }
}

fn editor_selection_after_vim_key(
    visual_was_active: bool,
    outcome: &vim_engine::VimKeyOutcome,
) -> Option<VimEditorSelection> {
    if outcome.summary.visual {
        return vim_editor_selection(
            &outcome.text,
            &outcome.summary,
            outcome.visual,
            outcome.visual_range.clone(),
            outcome.cursor_offset,
        );
    }
    if outcome.visual.is_some() {
        // Frozen visual selection while the `:` prompt is open: keep what
        // the editor is already showing.
        return None;
    }
    visual_was_active.then_some(VimEditorSelection::Single {
        range: outcome.cursor_offset..outcome.cursor_offset,
        reversed: false,
    })
}

/// How long a Vim status message stays on the prompt row.
const VIM_MESSAGE_LIFETIME: Duration = Duration::from_secs(4);

/// A Vim status message (ex errors, substitution counts) with a deadline.
pub(super) struct VimMessage {
    pub(super) text: String,
    pub(super) is_error: bool,
    pub(super) until: Instant,
}

/// Active block-insert session: the rows the engine replicates typed text
/// onto, and the cursor offsets to paint on each of them.
pub(super) struct VimBlockInsert {
    pub(super) rows: Vec<usize>,
    pub(super) anchor_column: usize,
    pub(super) offsets: Vec<usize>,
}

/// One completed Vim undo unit mapped onto the editor's native history.
#[derive(Clone)]
pub(super) struct VimUndoGroup {
    steps: usize,
    before_len: usize,
    before_hash: u64,
    before_cursor: usize,
    after_len: usize,
    after_hash: u64,
    after_cursor: usize,
}

struct OpenVimUndoGroup {
    steps: usize,
    before_len: usize,
    before_hash: u64,
    before_cursor: usize,
}

/// Vim undo units over the editor's native undo stack. Each Vim unit records
/// how many native undo entries it produced, so `u`/`<C-r>` replay exactly
/// that many native steps and the editor's history stays authoritative.
#[derive(Default)]
pub(super) struct VimUndoState {
    open: Option<OpenVimUndoGroup>,
    undo: Vec<VimUndoGroup>,
    redo: Vec<VimUndoGroup>,
}

fn text_fingerprint(text: &str) -> (usize, u64) {
    vim_engine::text_fingerprint(text)
}

impl VimUndoState {
    pub(super) fn begin(&mut self, cursor: usize, text: &str) {
        if self.open.is_some() {
            return;
        }
        let (before_len, before_hash) = text_fingerprint(text);
        self.open = Some(OpenVimUndoGroup {
            steps: 0,
            before_len,
            before_hash,
            before_cursor: cursor,
        });
    }

    pub(super) fn record_edit(
        &mut self,
        input_text: &str,
        outcome_text: &str,
        outcome_cursor: usize,
    ) {
        if let Some(open) = self.open.as_mut() {
            open.steps += 1;
            return;
        }
        // A change the engine did not bracket: its own native entry.
        let (before_len, before_hash) = text_fingerprint(input_text);
        let (after_len, after_hash) = text_fingerprint(outcome_text);
        self.undo.push(VimUndoGroup {
            steps: 1,
            before_len,
            before_hash,
            before_cursor: outcome_cursor,
            after_len,
            after_hash,
            after_cursor: outcome_cursor,
        });
        self.redo.clear();
    }

    pub(super) fn finish(&mut self, cursor: usize, text: &str) {
        let Some(open) = self.open.take() else {
            return;
        };
        if open.steps == 0 {
            return;
        }
        let (after_len, after_hash) = text_fingerprint(text);
        self.undo.push(VimUndoGroup {
            steps: open.steps,
            before_len: open.before_len,
            before_hash: open.before_hash,
            before_cursor: open.before_cursor,
            after_len,
            after_hash,
            after_cursor: cursor,
        });
        self.redo.clear();
    }

    /// Cursors the next undo/redo steps will restore, newest first.
    pub(super) fn cursor_hints(&self) -> (Vec<usize>, Vec<usize>) {
        (
            self.undo
                .iter()
                .rev()
                .map(|group| group.before_cursor)
                .collect(),
            self.redo
                .iter()
                .rev()
                .map(|group| group.after_cursor)
                .collect(),
        )
    }

    /// Pop the newest undo unit. With `validate`, the current text must be the
    /// unit's after state; otherwise the native history moved underneath us
    /// (host edit, native undo) and the stack is discarded.
    pub(super) fn pop_undo(&mut self, text: &str, validate: bool) -> Option<VimUndoGroup> {
        let group = self.undo.last()?;
        if validate && text_fingerprint(text) != (group.after_len, group.after_hash) {
            self.undo.clear();
            self.redo.clear();
            return None;
        }
        let group = self.undo.pop()?;
        self.redo.push(group.clone());
        Some(group)
    }

    pub(super) fn pop_redo(&mut self, text: &str, validate: bool) -> Option<VimUndoGroup> {
        let group = self.redo.last()?;
        if validate && text_fingerprint(text) != (group.before_len, group.before_hash) {
            self.undo.clear();
            self.redo.clear();
            return None;
        }
        let group = self.redo.pop()?;
        self.undo.push(group.clone());
        Some(group)
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Keystroke, VimArrow, VimEditorSelection, VimUndoState, editor_selection_after_vim_key,
        scroll_target,
    };
    use crate::app::vim_engine::{ScrollAnchor, SharedGlobals, VimEngine, keystroke_to_key};
    use vimcore::key::Key;

    fn feed_selection(
        engine: &mut VimEngine,
        text: &mut String,
        cursor: &mut usize,
        key: &str,
    ) -> Option<VimEditorSelection> {
        let visual_was_active = engine.summary().visual;
        engine.prepare_key(text, *cursor);
        let keystroke = Keystroke {
            key: key.to_string(),
            ..Keystroke::default()
        };
        let key = keystroke_to_key(&keystroke).unwrap();
        let outcome = engine.handle_key(text, key);
        let selection = editor_selection_after_vim_key(visual_was_active, &outcome);
        *cursor = outcome.cursor_offset;
        *text = outcome.text;
        selection
    }

    fn collapse(selection: Option<VimEditorSelection>) -> Option<std::ops::Range<usize>> {
        match selection {
            Some(VimEditorSelection::Single { range, .. }) => Some(range),
            Some(VimEditorSelection::Multiple { mut selections }) => Some(selections.remove(0).0),
            None => None,
        }
    }

    fn feed(
        engine: &mut VimEngine,
        text: &mut String,
        cursor: &mut usize,
        key: &str,
    ) -> Option<std::ops::Range<usize>> {
        collapse(feed_selection(engine, text, cursor, key))
    }

    fn feed_arrow(
        engine: &mut VimEngine,
        text: &mut String,
        cursor: &mut usize,
        arrow: VimArrow,
    ) -> Option<std::ops::Range<usize>> {
        feed(engine, text, cursor, arrow.key())
    }

    fn feed_key(
        engine: &mut VimEngine,
        text: &mut String,
        cursor: &mut usize,
        key: Key,
    ) -> Option<VimEditorSelection> {
        let visual_was_active = engine.summary().visual;
        engine.prepare_key(text, *cursor);
        let outcome = engine.handle_key(text, key);
        let selection = editor_selection_after_vim_key(visual_was_active, &outcome);
        *cursor = outcome.cursor_offset;
        *text = outcome.text;
        selection
    }

    #[test]
    fn characterwise_selection_keeps_the_cursor_direction() {
        let globals = SharedGlobals::default();
        let mut engine = VimEngine::new(&globals);
        let mut text = "abc".to_string();
        let mut cursor = 0;
        feed(&mut engine, &mut text, &mut cursor, "v");
        feed(&mut engine, &mut text, &mut cursor, "l");
        assert_eq!(
            feed_selection(&mut engine, &mut text, &mut cursor, "h"),
            Some(VimEditorSelection::Single {
                range: 0..1,
                reversed: false,
            })
        );

        let mut engine = VimEngine::new(&globals);
        let mut text = "abc".to_string();
        let mut cursor = 0;
        feed(&mut engine, &mut text, &mut cursor, "$");
        feed(&mut engine, &mut text, &mut cursor, "v");
        assert_eq!(
            feed_selection(&mut engine, &mut text, &mut cursor, "h"),
            Some(VimEditorSelection::Single {
                range: 1..3,
                reversed: true,
            })
        );
    }

    #[test]
    fn blockwise_visual_maps_to_multiple_editor_selections() {
        let globals = SharedGlobals::default();
        let mut engine = VimEngine::new(&globals);
        let mut text = "abc\ndef".to_string();
        let mut cursor = 0;
        assert_eq!(
            feed_key(&mut engine, &mut text, &mut cursor, Key::ctrl_char('v')),
            Some(VimEditorSelection::Single {
                range: 0..1,
                reversed: false,
            })
        );
        feed_key(&mut engine, &mut text, &mut cursor, Key::char('j'));
        match feed_key(&mut engine, &mut text, &mut cursor, Key::char('l')) {
            Some(VimEditorSelection::Multiple { selections }) => {
                assert_eq!(selections[0], (4..6, false));
                assert_eq!(selections[1], (0..2, false));
            }
            other => panic!("expected multiple selections, got {other:?}"),
        }
    }

    #[test]
    fn scroll_anchor_targets_stay_in_negative_offset_space() {
        assert_eq!(
            scroll_target(0., 150., 20., 100., ScrollAnchor::Cursor),
            -70.
        );
        assert_eq!(scroll_target(0., 40., 20., 100., ScrollAnchor::Cursor), 0.);
        assert_eq!(
            scroll_target(-50., 120., 20., 100., ScrollAnchor::Center),
            -130.
        );
        assert_eq!(
            scroll_target(-50., 120., 20., 100., ScrollAnchor::Top),
            -170.
        );
        assert_eq!(
            scroll_target(-50., 120., 20., 100., ScrollAnchor::Bottom),
            -90.
        );
    }

    #[test]
    fn visual_selection_tracks_characterwise_and_linewise_lifecycle() {
        let globals = SharedGlobals::default();
        let mut engine = VimEngine::new(&globals);
        let mut text = "one\ntwo\nthree".to_string();
        let mut cursor = 0;

        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "v"), Some(0..1));
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "l"), Some(0..2));
        assert_eq!(
            feed(&mut engine, &mut text, &mut cursor, "escape"),
            Some(cursor..cursor)
        );

        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "V"), Some(0..4));
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "j"), Some(0..8));
        assert_eq!(
            feed(&mut engine, &mut text, &mut cursor, "escape"),
            Some(cursor..cursor)
        );
    }

    #[test]
    fn arrows_spell_hjkl_outside_the_command_line() {
        use super::{VimArrow, arrow_key_for_mode};
        for (arrow, motion, named) in [
            (VimArrow::Left, "h", "left"),
            (VimArrow::Down, "j", "down"),
            (VimArrow::Up, "k", "up"),
            (VimArrow::Right, "l", "right"),
        ] {
            assert_eq!(arrow_key_for_mode(arrow, false), motion);
            assert_eq!(arrow_key_for_mode(arrow, true), named);
        }
    }

    #[test]
    fn visual_selection_tracks_arrow_key_movement() {
        let globals = SharedGlobals::default();
        let mut engine = VimEngine::new(&globals);
        let mut text = "one\ntwo\nthree".to_string();
        let mut cursor = 0;

        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "v"), Some(0..1));
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimArrow::Right),
            Some(0..2)
        );
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimArrow::Down),
            Some(0..6)
        );
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimArrow::Up),
            Some(0..2)
        );
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimArrow::Left),
            Some(0..1)
        );

        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "V"), Some(0..4));
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimArrow::Down),
            Some(0..8)
        );
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimArrow::Up),
            Some(0..4)
        );
    }

    #[test]
    fn visual_operators_consume_the_range_applied_to_the_editor() {
        let globals = SharedGlobals::default();
        let mut engine = VimEngine::new(&globals);
        let mut text = "abcdef".to_string();
        let mut cursor = 0;
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "v"), Some(0..1));
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "l"), Some(0..2));
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "d"), Some(0..0));
        assert_eq!(text, "cdef");

        let mut engine = VimEngine::new(&globals);
        let mut text = "abc".to_string();
        let mut cursor = 0;
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "v"), Some(0..1));
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "l"), Some(0..2));
        let selection = feed(&mut engine, &mut text, &mut cursor, "y");
        assert_eq!(selection, Some(cursor..cursor));
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "$"), None);
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "p"), None);
        assert_eq!(text, "abcab");

        let mut engine = VimEngine::new(&globals);
        let mut text = "abcdef".to_string();
        let mut cursor = 0;
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "v"), Some(0..1));
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "l"), Some(0..2));
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "l"), Some(0..3));
        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "c"), Some(0..0));
        assert_eq!(text, "def");
    }

    #[test]
    fn undo_state_groups_native_steps_per_vim_unit() {
        let mut state = VimUndoState::default();
        state.begin(0, "abc");
        state.record_edit("abc", "abcd", 4);
        state.record_edit("abcd", "abcde", 5);
        state.finish(5, "abcde");
        assert_eq!(state.cursor_hints(), (vec![0], vec![]));

        let group = state.pop_undo("abcde", true).expect("group");
        assert_eq!(group.steps, 2);
        assert_eq!(state.cursor_hints(), (vec![], vec![5]));
        let group = state.pop_redo("abc", true).expect("redo group");
        assert_eq!(group.steps, 2);
    }

    #[test]
    fn undo_state_discards_itself_when_the_text_moved() {
        let mut state = VimUndoState::default();
        state.begin(0, "abc");
        state.record_edit("abc", "abcd", 4);
        state.finish(4, "abcd");
        // A host edit changed the text: the native history no longer lines
        // up with the stack.
        assert!(state.pop_undo("hijacked", true).is_none());
        assert!(state.pop_undo("hijacked", false).is_none());
    }

    #[test]
    fn undo_state_tracks_ungrouped_edits() {
        let mut state = VimUndoState::default();
        state.record_edit("abc", "abcd", 4);
        assert_eq!(
            state.pop_undo("abcd", true).map(|group| group.steps),
            Some(1)
        );
    }
}
