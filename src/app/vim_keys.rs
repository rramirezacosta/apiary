//! Vim key handling for the document editor, backed by `vimcore`.
//!
//! The engine itself lives in [`super::vim_engine`]; this module owns the
//! GPUI glue: reading the editor state, routing keystrokes, and mirroring the
//! engine's text/cursor/selection back into the editor.

use super::*;
use super::vim_engine::{self, VimModeSummary};

#[derive(Clone, Copy)]
enum VimVisualArrow {
    Left,
    Right,
    Up,
    Down,
}

impl VimVisualArrow {
    fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        }
    }
}

impl Workspace {
    pub(super) fn vim_editor_context(
        &self,
        cx: &Context<Self>,
    ) -> Option<(Entity<EditorState>, String, usize, usize)> {
        self.active().map(|document| {
            (
                document.editor.clone(),
                document.editor.read(cx).value().to_string(),
                document.editor.read(cx).cursor_position().line as usize,
                document.editor.read(cx).cursor_position().character as usize,
            )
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
        if matches!(event.keystroke.key.as_str(), "escape" | "esc") {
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

    pub(super) fn on_vim_visual_left(
        &mut self,
        _: &VimVisualLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_visual_arrow(VimVisualArrow::Left, window, cx);
    }

    pub(super) fn on_vim_visual_right(
        &mut self,
        _: &VimVisualRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_visual_arrow(VimVisualArrow::Right, window, cx);
    }

    pub(super) fn on_vim_visual_up(
        &mut self,
        _: &VimVisualUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_visual_arrow(VimVisualArrow::Up, window, cx);
    }

    pub(super) fn on_vim_visual_down(
        &mut self,
        _: &VimVisualDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_vim_visual_arrow(VimVisualArrow::Down, window, cx);
    }

    fn on_vim_visual_arrow(
        &mut self,
        arrow: VimVisualArrow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.vim_mode
            || !self
                .active()
                .is_some_and(|document| document.vim_engine.summary().visual)
        {
            return;
        }
        let keystroke = Keystroke {
            key: arrow.key().to_string(),
            ..Default::default()
        };
        self.vimcore_key_down(&keystroke, window, cx);
    }

    /// Feed the key through the engine, then mirror its text, cursor and
    /// selection back into the editor.
    fn vimcore_key_down(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((editor, text, line, column)) = self.vim_editor_context(cx) else {
            return;
        };
        let Some(key) = vim_engine::keystroke_to_key(keystroke) else {
            return;
        };
        let cursor_offset = vim_engine::position_to_byte_offset(
            &text,
            Position::new(line as u32, column as u32),
        );
        // Viewport in lines, from the editor's scroll offset and geometry.
        let fallback_line_height = self.settings.editor_font_size as f32
            * self.settings.editor_line_spacing_percent as f32
            / 100.0;
        let (scroll_y, line_height, visible_rows) = {
            let state = editor.read(cx);
            let line_height = state
                .line_height()
                .map(|height| height.as_f32())
                .unwrap_or(fallback_line_height)
                .max(1.0);
            (
                state.scroll_offset().y.as_f32(),
                line_height,
                (state.input_bounds().size.height.as_f32() / line_height).max(1.0) as usize,
            )
        };
        let first_line = (scroll_y / line_height).max(0.0) as usize;
        let last_line = first_line + visible_rows.saturating_sub(1);
        let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
        let buffer_name = self
            .active()
            .map(|document| match &document.path {
                Some(path) => path.display().to_string(),
                None => document.title.clone(),
            })
            .unwrap_or_default();

        let Some(engine) = self.active_mut().map(|document| &mut document.vim_engine) else {
            return;
        };
        engine.set_viewport(Some((first_line, last_line)));
        engine.set_clipboard_read(clipboard);
        engine.set_buffer_name(buffer_name);
        if vim_engine::insert_mode_chord_passthrough(engine.summary().insert, keystroke) {
            // Insert-mode chords (Ctrl-r redo, Ctrl-a select all, ...) stay
            // with the editor.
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

        if let Some((range, replacement)) = vim_engine::text_diff(&text, &outcome.text) {
            editor.update(cx, |state, cx| {
                state.set_selected_range(range, cx);
                state.replace(replacement, window, cx);
            });
        }
        let mut position = vim_engine::byte_offset_to_position(&outcome.text, outcome.cursor_offset);
        let visual_range = editor_selection_after_vim_key(visual_was_active, &outcome);
        editor.update(cx, |state, cx| {
            state.set_cursor_position(position, window, cx);
            if let Some(range) = visual_range {
                state.set_selected_range(range, cx);
            }
        });
        if let Some(text) = outcome.effects.clipboard_write.take() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        let undo = outcome.effects.undo_requests > 0;
        let redo = outcome.effects.redo_requests > 0;
        if undo {
            window.dispatch_action(Box::new(Undo), cx);
        }
        if redo {
            window.dispatch_action(Box::new(Redo), cx);
        }
        if undo || redo {
            // The editor's history restored text and cursor: re-seed the
            // engine so its next command starts from the restored state.
            if let Some((_, text, line, column)) = self.vim_editor_context(cx) {
                position = Position::new(line as u32, column as u32);
                let offset = vim_engine::position_to_byte_offset(&text, position);
                if let Some(document) = self.active_mut() {
                    document.vim_engine.sync_cursor(&text, offset);
                    outcome.summary = document.vim_engine.summary();
                }
            }
        }
        Self::apply_vimcore_scroll(
            &editor,
            &outcome,
            first_line,
            visible_rows,
            line_height,
            cx,
        );

        self.status = self.vimcore_status_text(&outcome.summary);
        if let Some(message) = outcome.effects.status_message.take() {
            self.status = message;
        }
        if outcome.consumed {
            window.prevent_default();
            cx.stop_propagation();
        }
        cx.notify();

        // Ex host commands run last: `:q` may drop the document this key was
        // aimed at.
        if outcome.effects.save_requests > 0 {
            self.save_active(window, cx);
        }
        if outcome.effects.close_requests > 0 {
            self.close_active(window, cx);
        }
    }

    fn apply_vimcore_scroll(
        editor: &Entity<EditorState>,
        outcome: &vim_engine::VimKeyOutcome,
        first_line: usize,
        visible_rows: usize,
        line_height: f32,
        cx: &mut Context<Self>,
    ) {
        let mut top = first_line;
        if let Some(delta) = outcome.effects.scroll_lines {
            let new_top = (top as i64 + delta as i64).max(0) as usize;
            top = new_top;
            editor.update(cx, |state, cx| {
                state.set_scroll_y_f64(new_top as f64 * line_height as f64, cx);
            });
        }
        if let Some((line, anchor)) = outcome.effects.scroll_to_line {
            let bottom = top + visible_rows.saturating_sub(1);
            let target = match anchor {
                vim_engine::ScrollAnchor::Top => line,
                vim_engine::ScrollAnchor::Center => line.saturating_sub(visible_rows / 2),
                vim_engine::ScrollAnchor::Bottom => {
                    line.saturating_sub(visible_rows.saturating_sub(1))
                }
                vim_engine::ScrollAnchor::Cursor => {
                    if line < top {
                        line
                    } else if line > bottom {
                        line.saturating_sub(visible_rows.saturating_sub(1))
                    } else {
                        top
                    }
                }
            };
            if target != top {
                editor.update(cx, |state, cx| {
                    state.set_scroll_y_f64(target as f64 * line_height as f64, cx);
                });
            }
        }
    }

    fn vimcore_status_text(&self, summary: &VimModeSummary) -> String {
        if let Some(line) = &summary.command_line {
            return line.clone();
        }
        let prefix = if self.settings.ui_language == "es" {
            "Modo Vim"
        } else {
            "Vim mode"
        };
        let mut status = format!("{prefix} · {}", summary.indicator);
        if !summary.showcmd.is_empty() {
            status.push_str(" · ");
            status.push_str(&summary.showcmd);
        }
        status
    }
}

fn editor_selection_after_vim_key(
    visual_was_active: bool,
    outcome: &vim_engine::VimKeyOutcome,
) -> Option<std::ops::Range<usize>> {
    if outcome.summary.visual {
        Some(
            outcome
                .visual_range
                .clone()
                .unwrap_or(outcome.cursor_offset..outcome.cursor_offset),
        )
    } else if visual_was_active {
        Some(outcome.cursor_offset..outcome.cursor_offset)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Keystroke, VimVisualArrow, editor_selection_after_vim_key};
    use crate::app::vim_engine::{SharedGlobals, VimEngine, keystroke_to_key};

    fn feed(
        engine: &mut VimEngine,
        text: &mut String,
        cursor: &mut usize,
        key: &str,
    ) -> Option<std::ops::Range<usize>> {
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

    fn feed_arrow(
        engine: &mut VimEngine,
        text: &mut String,
        cursor: &mut usize,
        arrow: VimVisualArrow,
    ) -> Option<std::ops::Range<usize>> {
        feed(engine, text, cursor, arrow.key())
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
    fn visual_selection_tracks_arrow_key_movement() {
        let globals = SharedGlobals::default();
        let mut engine = VimEngine::new(&globals);
        let mut text = "one\ntwo\nthree".to_string();
        let mut cursor = 0;

        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "v"), Some(0..1));
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimVisualArrow::Right),
            Some(0..2)
        );
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimVisualArrow::Down),
            Some(0..6)
        );
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimVisualArrow::Up),
            Some(0..2)
        );
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimVisualArrow::Left),
            Some(0..1)
        );

        assert_eq!(feed(&mut engine, &mut text, &mut cursor, "V"), Some(0..4));
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimVisualArrow::Down),
            Some(0..8)
        );
        assert_eq!(
            feed_arrow(&mut engine, &mut text, &mut cursor, VimVisualArrow::Up),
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
}
