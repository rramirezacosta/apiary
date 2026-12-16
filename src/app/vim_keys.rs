//! Vim key handling for the document editor.

use super::*;
use super::vim_engine::{self, VimModeSummary};

impl Workspace {
    pub(super) fn vim_clear_pending(&mut self) {
        self.vim_pending_command = None;
        self.vim_operator_count = None;
        self.vim_count = None;
        self.vim_pending_g = false;
        self.vim_expect_replace = false;
        self.vim_expect_find = None;
    }

    pub(super) fn vim_status_text(&self) -> String {
        let (en, es) = if self.vim_insert_mode {
            ("INSERT", "INSERTAR")
        } else if self.vim_anchor.is_some() && self.vim_visual_linewise {
            ("V-LINE", "V-LÍNEA")
        } else if self.vim_anchor.is_some() {
            ("VISUAL", "VISUAL")
        } else {
            ("NORMAL", "NORMAL")
        };
        let mut status = match self.settings.ui_language.as_str() {
            "es" => format!("Modo Vim · {es}"),
            _ => format!("Vim mode · {en}"),
        };
        if let Some(count) = self.vim_count {
            status.push_str(&format!(" · {count}"));
        }
        if let Some(op) = self.vim_pending_command {
            status.push_str(&format!(" · {op}"));
        }
        if self.vim_pending_g {
            status.push_str(" · g");
        }
        status
    }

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

    pub(super) fn vim_combined_count(&self) -> Option<usize> {
        match (self.vim_operator_count, self.vim_count) {
            (Some(operator), Some(motion)) => Some(operator * motion),
            (Some(operator), None) => Some(operator),
            (None, motion) => motion,
        }
    }

    pub(super) fn vim_sync_visual_selection(&mut self, cx: &mut Context<Self>) {
        let Some(anchor) = self.vim_anchor else {
            return;
        };
        let Some((editor, text, line, column)) = self.vim_editor_context(cx) else {
            return;
        };
        let anchor = vim_clamp_position(&text, anchor.0, anchor.1);
        let (cursor_line, cursor_column) = vim_clamp_position(&text, line, column);
        let range = if self.vim_visual_linewise {
            let from = anchor.0.min(cursor_line);
            let to = anchor.0.max(cursor_line);
            vim_offset_of(&text, from, 0)
                ..vim_offset_of(&text, to, vim_line_len(&text, to))
        } else {
            let anchor_offset = vim_offset_of(&text, anchor.0, anchor.1);
            let cursor_offset = vim_offset_of(&text, cursor_line, cursor_column);
            let (start, end, end_line) = if anchor_offset <= cursor_offset {
                (anchor_offset, cursor_offset, cursor_line)
            } else {
                (cursor_offset, anchor_offset, anchor.0)
            };
            start..vim_inclusive_end(&text, end, end_line)
        };
        editor.update(cx, |state, cx| {
            state.set_selected_range(range, cx);
        });
    }

    pub(super) fn vim_exit_visual(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.vim_anchor = None;
        self.vim_visual_linewise = false;
        if let Some((editor, text, line, column)) = self.vim_editor_context(cx) {
            let offset = vim_offset_of(&text, line, column);
            editor.update(cx, |state, cx| {
                state.set_selected_range(offset..offset, cx);
            });
        }
    }

    pub(super) fn vim_execute_motion(
        &mut self,
        motion: VimMotion,
        op: Option<char>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((editor, text, line, column)) = self.vim_editor_context(cx) else {
            return;
        };
        let count = self.vim_combined_count();
        if let Some(op) = op {
            if let Some(edit) = vim_apply_operator(&text, line, column, op, motion, count) {
                self.vim_register = edit.register;
                self.vim_register_linewise = edit.register_linewise;
                self.vim_set_value(editor, edit.text, edit.line, edit.column, window, cx);
                if edit.enter_insert {
                    self.vim_insert_mode = true;
                }
            }
            return;
        }
        if let Some(((next_line, next_column), _)) =
            vim_motion_target(&text, line, column, motion, count)
        {
            editor.update(cx, |state, cx| {
                state.set_cursor_position(
                    Position::new(next_line as u32, next_column as u32),
                    window,
                    cx,
                );
            });
            if self.vim_anchor.is_some() {
                self.vim_sync_visual_selection(cx);
            }
        }
    }

    pub(super) fn vim_apply_visual(&mut self, op: char, window: &mut Window, cx: &mut Context<Self>) {
        let Some(anchor) = self.vim_anchor else {
            return;
        };
        let Some((editor, text, line, column)) = self.vim_editor_context(cx) else {
            return;
        };
        let anchor = vim_clamp_position(&text, anchor.0, anchor.1);
        let edit = if self.vim_visual_linewise {
            vim_apply_lines(
                &text,
                anchor.0.min(line),
                anchor.0.max(line),
                op,
                line,
                column,
            )
        } else {
            let anchor_offset = vim_offset_of(&text, anchor.0, anchor.1);
            let cursor_offset = vim_offset_of(&text, line, column);
            let (start, end, end_line) = if anchor_offset <= cursor_offset {
                (anchor_offset, cursor_offset, line)
            } else {
                (cursor_offset, anchor_offset, anchor.0)
            };
            let end = vim_inclusive_end(&text, end, end_line);
            vim_apply_range(&text, start, end, op, line, column)
        };
        self.vim_register = edit.register;
        self.vim_register_linewise = edit.register_linewise;
        self.vim_set_value(editor, edit.text, edit.line, edit.column, window, cx);
        if edit.enter_insert {
            self.vim_insert_mode = true;
        }
        self.vim_exit_visual(window, cx);
    }

    pub(super) fn vim_visual_put(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(anchor) = self.vim_anchor else {
            return;
        };
        let Some((editor, text, line, column)) = self.vim_editor_context(cx) else {
            return;
        };
        let saved_register = self.vim_register.clone();
        let saved_linewise = self.vim_register_linewise;
        let anchor = vim_clamp_position(&text, anchor.0, anchor.1);
        if self.vim_visual_linewise || saved_linewise {
            let from = anchor.0.min(line);
            let to = anchor.0.max(line);
            let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
            let replaced = lines[from..=to].join("\n");
            let saved_lines: Vec<String> =
                saved_register.split('\n').map(str::to_string).collect();
            lines.splice(from..=to, saved_lines);
            self.vim_register = replaced;
            self.vim_register_linewise = true;
            let new_column = vim_first_nonblank_column(&lines[from]);
            self.vim_set_value(editor, lines.join("\n"), from, new_column, window, cx);
        } else {
            let anchor_offset = vim_offset_of(&text, anchor.0, anchor.1);
            let cursor_offset = vim_offset_of(&text, line, column);
            let (start, end, end_line) = if anchor_offset <= cursor_offset {
                (anchor_offset, cursor_offset, line)
            } else {
                (cursor_offset, anchor_offset, anchor.0)
            };
            let end = vim_inclusive_end(&text, end, end_line);
            let edit = vim_apply_range(&text, start, end, 'd', line, column);
            self.vim_register = edit.register;
            self.vim_register_linewise = false;
            if let Some((new_text, new_line, new_column)) =
                vim_put(&edit.text, edit.line, edit.column, &saved_register, false, false, 1)
            {
                self.vim_set_value(editor, new_text, new_line, new_column, window, cx);
            } else {
                self.vim_set_value(editor, edit.text, edit.line, edit.column, window, cx);
            }
        }
        self.vim_exit_visual(window, cx);
    }

    pub(super) fn vim_visual_shift(&mut self, indent: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(anchor) = self.vim_anchor else {
            return;
        };
        let Some((editor, text, line, column)) = self.vim_editor_context(cx) else {
            return;
        };
        let anchor = vim_clamp_position(&text, anchor.0, anchor.1);
        let from = anchor.0.min(line);
        let count = anchor.0.max(line) - from + 1;
        let shifted = vim_shift_lines(&text, from, count, indent);
        self.vim_set_value(editor, shifted, line, column, window, cx);
        self.vim_sync_visual_selection(cx);
    }

    pub(super) fn vim_execute_find(
        &mut self,
        kind: char,
        target: char,
        op: Option<char>,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((editor, text, line, column)) = self.vim_editor_context(cx) else {
            return;
        };
        let forward = matches!(kind, 'f' | 't');
        let before = matches!(kind, 't' | 'T');
        let mut found = column;
        let mut found_any = false;
        for _ in 0..count.max(1) {
            match vim_find_char(&text, line, found, target, forward, before) {
                Some(next) => {
                    found = next;
                    found_any = true;
                }
                None => break,
            }
        }
        if !found_any {
            return;
        }
        if let Some(op) = op {
            let cursor_offset = vim_offset_of(&text, line, column);
            let found_offset = vim_offset_of(&text, line, found);
            let (start, end) = match kind {
                'f' => (cursor_offset, vim_inclusive_end(&text, found_offset, line)),
                't' => (cursor_offset, found_offset),
                'F' => (found_offset, vim_inclusive_end(&text, cursor_offset, line)),
                _ => (
                    vim_next_offset(&text, found_offset),
                    vim_inclusive_end(&text, cursor_offset, line),
                ),
            };
            if start > end {
                return;
            }
            let edit = vim_apply_range(&text, start, end, op, line, column);
            self.vim_register = edit.register;
            self.vim_register_linewise = edit.register_linewise;
            self.vim_set_value(editor, edit.text, edit.line, edit.column, window, cx);
            if edit.enter_insert {
                self.vim_insert_mode = true;
            }
            return;
        }
        editor.update(cx, |state, cx| {
            state.set_cursor_position(
                Position::new(line as u32, found as u32),
                window,
                cx,
            );
        });
        if self.vim_anchor.is_some() {
            self.vim_sync_visual_selection(cx);
        }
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
        if vim_engine::enabled() {
            self.vimcore_key_down(event, window, cx);
            return;
        }
        let modifiers = &event.keystroke.modifiers;
        let raw_key = event.keystroke.key.as_str();
        let ctrl_or_platform =
            modifiers.control || modifiers.alt || modifiers.platform || modifiers.function;

        if self.vim_insert_mode {
            if raw_key == "escape" && !ctrl_or_platform {
                window.prevent_default();
                cx.stop_propagation();
                self.vim_insert_mode = false;
                self.vim_clear_pending();
                if let Some((editor, text, line, column)) = self.vim_editor_context(cx) {
                    let column =
                        column.saturating_sub(1).min(vim_line_len(&text, line).saturating_sub(1));
                    editor.update(cx, |state, cx| {
                        state.set_cursor_position(
                            Position::new(line as u32, column as u32),
                            window,
                            cx,
                        );
                    });
                }
                self.status = self.vim_status_text();
                cx.notify();
            }
            return;
        }

        if modifiers.control && raw_key.eq_ignore_ascii_case("r") {
            window.prevent_default();
            cx.stop_propagation();
            self.vim_clear_pending();
            window.dispatch_action(Box::new(Redo), cx);
            self.status = self.vim_status_text();
            cx.notify();
            return;
        }
        if ctrl_or_platform {
            return;
        }

        if raw_key == "escape" {
            window.prevent_default();
            cx.stop_propagation();
            self.vim_clear_pending();
            if self.vim_anchor.is_some() {
                self.vim_exit_visual(window, cx);
            }
            self.status = self.vim_status_text();
            cx.notify();
            return;
        }

        let motion_key = match raw_key {
            "arrowleft" | "backspace" => Some(VimMotion::Left),
            "arrowright" | "space" => Some(VimMotion::Right),
            "arrowup" => Some(VimMotion::Up),
            "arrowdown" | "enter" => Some(VimMotion::Down),
            _ => None,
        };
        let cmd: Option<char> = if motion_key.is_some() {
            None
        } else if raw_key.len() == 1 {
            let c = raw_key.chars().next().unwrap();
            Some(if c.is_ascii_uppercase() {
                c
            } else if modifiers.shift {
                vim_shifted_char(c)
            } else {
                c.to_ascii_lowercase()
            })
        } else {
            None
        };
        if motion_key.is_none() && cmd.is_none() {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();

        // A pending replace consumes this keypress as the replacement char.
        if self.vim_expect_replace {
            self.vim_expect_replace = false;
            if let Some(replacement) = cmd {
                if let Some((editor, text, line, column)) = self.vim_editor_context(cx) {
                    let count = self.vim_count.unwrap_or(1);
                    if let Some(new_text) =
                        vim_replace_chars(&text, line, column, count, replacement)
                    {
                        self.vim_set_value(editor, new_text, line, column, window, cx);
                    }
                }
            }
            self.vim_count = None;
            self.status = self.vim_status_text();
            cx.notify();
            return;
        }

        // A pending find consumes this keypress as the target char.
        if let Some((kind, find_count)) = self.vim_expect_find.take() {
            if let Some(target) = cmd {
                let op = self.vim_pending_command.take();
                let total = self.vim_operator_count.unwrap_or(1) * find_count.unwrap_or(1);
                self.vim_execute_find(kind, target, op, total, window, cx);
            }
            self.vim_clear_pending();
            self.status = self.vim_status_text();
            cx.notify();
            return;
        }

        // Count prefix (0 alone is the LineStart motion).
        if let Some(digit) = cmd.filter(|c| c.is_ascii_digit()) {
            if self.vim_count.is_some() || digit != '0' {
                let value = digit as usize - '0' as usize;
                self.vim_count = Some((self.vim_count.unwrap_or(0) * 10 + value).min(9999));
                self.status = self.vim_status_text();
                cx.notify();
                return;
            }
        }

        // Pending g: gg (first line) or ge (word end backward).
        if self.vim_pending_g {
            self.vim_pending_g = false;
            let motion = match cmd {
                Some('g') => Some(VimMotion::FirstLine),
                Some('e') => Some(VimMotion::WordEndBackward),
                _ => None,
            };
            match motion {
                Some(motion) => {
                    let op = self.vim_pending_command.take();
                    self.vim_execute_motion(motion, op, window, cx);
                }
                None => {}
            }
            self.vim_clear_pending();
            self.status = self.vim_status_text();
            cx.notify();
            return;
        }
        if cmd == Some('g') {
            self.vim_pending_g = true;
            self.status = self.vim_status_text();
            cx.notify();
            return;
        }

        // Visual-mode keys (motions fall through to the dispatch below).
        if self.vim_anchor.is_some() {
            match cmd {
                Some('v') => {
                    if self.vim_visual_linewise {
                        self.vim_visual_linewise = false;
                        self.vim_sync_visual_selection(cx);
                    } else {
                        self.vim_exit_visual(window, cx);
                    }
                    self.vim_clear_pending();
                    self.status = self.vim_status_text();
                    cx.notify();
                    return;
                }
                Some('V') => {
                    if self.vim_visual_linewise {
                        self.vim_exit_visual(window, cx);
                    } else {
                        self.vim_visual_linewise = true;
                        self.vim_sync_visual_selection(cx);
                    }
                    self.vim_clear_pending();
                    self.status = self.vim_status_text();
                    cx.notify();
                    return;
                }
                Some('d' | 'x') => {
                    self.vim_apply_visual('d', window, cx);
                    self.vim_clear_pending();
                    self.status = self.vim_status_text();
                    cx.notify();
                    return;
                }
                Some('y') => {
                    self.vim_apply_visual('y', window, cx);
                    self.vim_clear_pending();
                    self.status = self.vim_status_text();
                    cx.notify();
                    return;
                }
                Some('c') => {
                    self.vim_apply_visual('c', window, cx);
                    self.vim_clear_pending();
                    self.status = self.vim_status_text();
                    cx.notify();
                    return;
                }
                Some('p') => {
                    self.vim_visual_put(window, cx);
                    self.vim_clear_pending();
                    self.status = self.vim_status_text();
                    cx.notify();
                    return;
                }
                Some('>') => {
                    self.vim_visual_shift(true, window, cx);
                    self.vim_count = None;
                    self.status = self.vim_status_text();
                    cx.notify();
                    return;
                }
                Some('<') => {
                    self.vim_visual_shift(false, window, cx);
                    self.vim_count = None;
                    self.status = self.vim_status_text();
                    cx.notify();
                    return;
                }
                Some(kind @ ('f' | 'F' | 't' | 'T')) => {
                    self.vim_expect_find = Some((kind, self.vim_count.take()));
                    self.status = self.vim_status_text();
                    cx.notify();
                    return;
                }
                _ => {
                    let is_motion = motion_key.is_some()
                        || cmd.is_some_and(|c| vim_motion_for_char(c).is_some());
                    if !is_motion {
                        self.vim_count = None;
                        self.status = self.vim_status_text();
                        cx.notify();
                        return;
                    }
                }
            }
        }

        // Pending operator: doubled letter is linewise, otherwise a motion.
        if let Some(op) = self.vim_pending_command {
            if cmd == Some(op) && matches!(op, 'd' | 'y' | 'c') {
                let total = self.vim_combined_count().unwrap_or(1);
                if let Some((editor, text, line, column)) = self.vim_editor_context(cx) {
                    let edit = vim_apply_lines(&text, line, line + total - 1, op, line, column);
                    self.vim_register = edit.register;
                    self.vim_register_linewise = edit.register_linewise;
                    self.vim_set_value(editor, edit.text, edit.line, edit.column, window, cx);
                    if edit.enter_insert {
                        self.vim_insert_mode = true;
                    }
                }
                self.vim_clear_pending();
                self.status = self.vim_status_text();
                cx.notify();
                return;
            }
            if matches!(cmd, Some('f' | 'F' | 't' | 'T')) {
                self.vim_expect_find = Some((cmd.unwrap(), self.vim_count.take()));
                self.status = self.vim_status_text();
                cx.notify();
                return;
            }
            let motion = motion_key.or_else(|| cmd.and_then(vim_motion_for_char));
            if let Some(motion) = motion {
                self.vim_execute_motion(motion, Some(op), window, cx);
            }
            self.vim_clear_pending();
            self.status = self.vim_status_text();
            cx.notify();
            return;
        }

        // Plain motions (also extend the selection in visual mode).
        let motion = motion_key.or_else(|| cmd.and_then(vim_motion_for_char));
        if let Some(motion) = motion {
            self.vim_execute_motion(motion, None, window, cx);
            self.vim_count = None;
            self.status = self.vim_status_text();
            cx.notify();
            return;
        }

        match cmd {
            Some(kind @ ('f' | 'F' | 't' | 'T')) => {
                self.vim_expect_find = Some((kind, self.vim_count.take()));
            }
            Some(op @ ('d' | 'y' | 'c')) => {
                self.vim_operator_count = self.vim_count.take();
                self.vim_pending_command = Some(op);
            }
            Some('x') => {
                let count = self.vim_count.take().unwrap_or(1);
                if let Some((editor, text, line, column)) = self.vim_editor_context(cx) {
                    if let Some(edit) = vim_delete_characters(&text, line, column, count) {
                        self.vim_register = edit.register;
                        self.vim_register_linewise = false;
                        self.vim_set_value(editor, edit.text, edit.line, edit.column, window, cx);
                    }
                }
            }
            Some('s') => {
                let count = self.vim_count.take().unwrap_or(1);
                if let Some((editor, text, line, column)) = self.vim_editor_context(cx) {
                    if let Some(mut edit) = vim_delete_characters(&text, line, column, count) {
                        self.vim_register = edit.register;
                        self.vim_register_linewise = false;
                        edit.enter_insert = true;
                        self.vim_set_value(editor, edit.text, edit.line, edit.column, window, cx);
                        self.vim_insert_mode = true;
                    }
                }
            }
            Some('S') => {
                let count = self.vim_count.take().unwrap_or(1);
                if let Some((editor, text, line, column)) = self.vim_editor_context(cx) {
                    let edit = vim_apply_lines(&text, line, line + count - 1, 'c', line, column);
                    self.vim_register = edit.register;
                    self.vim_register_linewise = true;
                    self.vim_set_value(editor, edit.text, edit.line, edit.column, window, cx);
                    self.vim_insert_mode = true;
                }
            }
            Some('C') => {
                self.vim_execute_motion(VimMotion::LineEnd, Some('c'), window, cx);
                self.vim_count = None;
            }
            Some('D') => {
                self.vim_execute_motion(VimMotion::LineEnd, Some('d'), window, cx);
                self.vim_count = None;
            }
            Some('Y') => {
                self.vim_execute_motion(VimMotion::LineEnd, Some('y'), window, cx);
                self.vim_count = None;
            }
            Some('X') => {
                self.vim_execute_motion(VimMotion::Left, Some('d'), window, cx);
                self.vim_count = None;
            }
            Some('p') | Some('P') => {
                let after = cmd == Some('p');
                let count = self.vim_count.take().unwrap_or(1);
                if self.vim_register_linewise || !self.vim_register.is_empty() {
                    if let Some((editor, text, line, column)) = self.vim_editor_context(cx) {
                        if let Some((new_text, new_line, new_column)) = vim_put(
                            &text,
                            line,
                            column,
                            &self.vim_register,
                            self.vim_register_linewise,
                            after,
                            count,
                        ) {
                            self.vim_set_value(editor, new_text, new_line, new_column, window, cx);
                        }
                    }
                }
            }
            Some('u') => {
                self.vim_count = None;
                window.dispatch_action(Box::new(Undo), cx);
            }
            Some('J') => {
                let count = self.vim_count.take().unwrap_or(2);
                if let Some((editor, text, line, _column)) = self.vim_editor_context(cx) {
                    let (new_text, new_line, new_column) = vim_join_lines(&text, line, count);
                    self.vim_set_value(editor, new_text, new_line, new_column, window, cx);
                }
            }
            Some('>') | Some('<') => {
                let indent = cmd == Some('>');
                let count = self.vim_count.take().unwrap_or(1);
                if let Some((editor, text, line, column)) = self.vim_editor_context(cx) {
                    let shifted = vim_shift_lines(&text, line, count, indent);
                    self.vim_set_value(editor, shifted, line, column, window, cx);
                }
            }
            Some('r') => {
                self.vim_expect_replace = true;
            }
            Some('v') | Some('V') => {
                if let Some((_, _, line, column)) = self.vim_editor_context(cx) {
                    self.vim_anchor = Some((line, column));
                    self.vim_visual_linewise = cmd == Some('V');
                    self.vim_count = None;
                    self.vim_sync_visual_selection(cx);
                }
            }
            Some('i') => {
                self.vim_count = None;
                self.vim_insert_mode = true;
            }
            Some('a') => {
                self.vim_count = None;
                self.vim_move_after_cursor(window, cx);
                self.vim_insert_mode = true;
            }
            Some('A') => {
                self.vim_count = None;
                self.vim_move_line_boundary(false, window, cx);
                self.vim_insert_mode = true;
            }
            Some('I') => {
                self.vim_count = None;
                self.vim_move_line_boundary(true, window, cx);
                self.vim_insert_mode = true;
            }
            Some('o') => {
                self.vim_count = None;
                self.vim_open_line(false, window, cx);
                self.vim_insert_mode = true;
            }
            Some('O') => {
                self.vim_count = None;
                self.vim_open_line(true, window, cx);
                self.vim_insert_mode = true;
            }
            _ => {
                self.vim_count = None;
            }
        }
        self.status = self.vim_status_text();
        cx.notify();
    }

    /// vimcore path (Phase 1): feed the key through the engine, then mirror
    /// its text, cursor and selection back into the editor.
    fn vimcore_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((editor, text, line, column)) = self.vim_editor_context(cx) else {
            return;
        };
        let Some(key) = vim_engine::keystroke_to_key(&event.keystroke) else {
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
        let clipboard = cx
            .read_from_clipboard()
            .and_then(|item| item.text());
        let buffer_name = self
            .active()
            .map(|document| match &document.path {
                Some(path) => path.display().to_string(),
                None => document.title.clone(),
            })
            .unwrap_or_default();

        let engine = self
            .vim_engine
            .get_or_insert_with(vim_engine::VimEngine::new);
        engine.set_viewport(Some((first_line, last_line)));
        engine.set_clipboard_read(clipboard);
        engine.set_buffer_name(buffer_name);
        if vim_engine::insert_mode_chord_passthrough(engine.summary().insert, &event.keystroke) {
            // Insert-mode chords (Ctrl-r redo, Ctrl-a select all, ...) stay
            // with the editor, exactly as before vimcore.
            return;
        }
        engine.prepare_key(&text, cursor_offset);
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
        let visual_range = outcome.visual_range.clone();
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
                if let Some(engine) = self.vim_engine.as_mut() {
                    engine.sync_cursor(&text, offset);
                    outcome.summary = engine.summary();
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

        self.vim_insert_mode = outcome.summary.insert;
        self.vim_visual_linewise = outcome.summary.visual_linewise;
        self.vim_anchor = outcome
            .summary
            .visual
            .then(|| (position.line as usize, position.character as usize));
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

    pub(super) fn vim_move_after_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((editor, text, position)) = self.active().map(|document| {
            (
                document.editor.clone(),
                document.editor.read(cx).value().to_string(),
                document.editor.read(cx).cursor_position(),
            )
        }) else {
            return;
        };
        let (line, column) = vim_append_position(
            &text,
            position.line as usize,
            position.character as usize,
        );
        editor.update(cx, |state, cx| {
            state.set_cursor_position(Position::new(line as u32, column as u32), window, cx);
        });
    }

    pub(super) fn vim_move_line_boundary(
        &mut self,
        start: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((editor, text, position)) = self.active().map(|document| {
            (
                document.editor.clone(),
                document.editor.read(cx).value().to_string(),
                document.editor.read(cx).cursor_position(),
            )
        }) else {
            return;
        };
        let line = (position.line as usize).min(text.split('\n').count().saturating_sub(1));
        let column = if start {
            0
        } else {
            text.split('\n')
                .nth(line)
                .map(|line| line.chars().count())
                .unwrap_or(0)
        };
        editor.update(cx, |state, cx| {
            state.set_cursor_position(Position::new(line as u32, column as u32), window, cx);
        });
    }


    pub(super) fn vim_open_line(&mut self, above: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((editor, mut lines, position)) = self.active().map(|document| {
            (
                document.editor.clone(),
                document.editor.read(cx).value().split('\n').map(str::to_string).collect::<Vec<_>>(),
                document.editor.read(cx).cursor_position(),
            )
        }) else {
            return;
        };
        let line = (position.line as usize).min(lines.len().saturating_sub(1));
        let insert_at = if above { line } else { (line + 1).min(lines.len()) };
        lines.insert(insert_at, String::new());
        self.vim_set_lines(editor, lines, insert_at, 0, window, cx);
    }

    pub(super) fn vim_set_lines(
        &mut self,
        editor: Entity<EditorState>,
        lines: Vec<String>,
        line: usize,
        column: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.vim_set_value(editor, lines.join("\n"), line, column, window, cx);
    }

    pub(super) fn vim_set_value(
        &mut self,
        editor: Entity<EditorState>,
        value: String,
        line: usize,
        column: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        editor.update(cx, |state, cx| {
            state.set_value(value, window, cx);
            state.set_cursor_position(Position::new(line as u32, column as u32), window, cx);
        });
    }
}
