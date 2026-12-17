//! vimcore-backed Vim engine.
//!
//! vimcore is host-agnostic, so this module adapts the GPUI editor text to
//! `VimBuffer`/`VimBufferMut` and collects host side effects for the caller
//! to apply.

use std::ops::Range;

use vimcore::{
    buffer::{VimBuffer, VimBufferMut},
    host::VimHost,
    key::{Key, KeyKind, Modifiers as VimModifiers},
    mode::{Mode, VisualKind},
    state::{Ctx, KeyResult, VimState},
};

use super::*;

pub(super) use vimcore::host::ScrollAnchor;
pub(super) use vimcore::state::SharedGlobals;

/// Long-lived engine session: one `VimState` per workspace (registers, marks
/// and pending command state survive between keys).
pub(super) struct VimEngine {
    state: VimState,
    clipboard: Option<String>,
    last_text: Option<String>,
    viewport: Option<(usize, usize)>,
    buffer_name: String,
}

impl VimEngine {
    /// Registers and macros shared by every document's engine.
    pub(super) fn fresh_globals() -> SharedGlobals {
        VimState::new().shared_globals()
    }

    pub(super) fn new(globals: &SharedGlobals) -> Self {
        let mut state = VimState::new();
        state.share_globals(globals);
        if let Some(text) = vimrc_text() {
            let config = vimcore::config::parse(&text);
            state.apply_config(&config);
            // Mappings can create ambiguous prefixes (e.g. insert `jk`).
            // The 'timeoutlen' flush is not wired yet: the host owns timers,
            // and there is no timer plumbing in this integration so far.
        }
        Self {
            state,
            clipboard: None,
            last_text: None,
            viewport: None,
            buffer_name: String::new(),
        }
    }

    /// Adopt the host's visible line range for scroll motions (`H`/`M`/`L`,
    /// `C-d`, `zz`, ...). `None` means the whole buffer is visible.
    pub(super) fn set_viewport(&mut self, viewport: Option<(usize, usize)>) {
        self.viewport = viewport;
    }

    /// Seed the system clipboard contents read at key time; `"+` register
    /// operations read from here.
    pub(super) fn set_clipboard_read(&mut self, text: Option<String>) {
        self.clipboard = text;
    }

    /// Name used by `:w` and the `"%` register.
    pub(super) fn set_buffer_name(&mut self, name: String) {
        self.buffer_name = name;
    }

    /// Align the engine with the host before a key. Normal mode always adopts
    /// the host cursor (clicks, undo, document switches). Insert/replace mode
    /// keeps the engine's cursor while the host agrees with it, because
    /// re-seeding would clamp a line-end insert position back onto the last
    /// character; a host-side move or external edit (mouse, IME) is adopted.
    pub(super) fn prepare_key(&mut self, text: &str, cursor_offset: usize) {
        let insert = matches!(self.state.mode(), Mode::Insert | Mode::Replace);
        let host_moved =
            cursor_offset != self.state.cursor_offset() || self.last_text.as_deref() != Some(text);
        if !insert || host_moved {
            self.sync_cursor(text, cursor_offset);
        }
        self.last_text = Some(text.to_string());
    }

    /// Point the engine cursor at the host cursor.
    pub(super) fn sync_cursor(&mut self, text: &str, offset: usize) {
        let mirror = VimMirror::new(text);
        self.state.set_cursor_offset(&mirror, offset);
    }

    /// Place typed text through the engine (printable keys it declined in
    /// insert/replace mode). Records the text for `.`/macro replay and runs
    /// it through the insert pipeline so replace-mode overwrite and the
    /// insert-session replica stay correct.
    pub(super) fn insert_text(&mut self, text: &str, typed: &str) -> VimKeyOutcome {
        self.state.record_typed_text(typed);
        let mut mirror = VimMirror::new(text);
        let mut host = self.host_for(&mirror);
        {
            let mut ctx = Ctx {
                buf: &mut mirror,
                host: &mut host,
            };
            self.state.insert_text_at_cursor(&mut ctx, typed);
        }
        self.finish(mirror, host, true)
    }

    /// Feed one keystroke over a mirror of `text` and report what the caller
    /// must apply back to the editor.
    pub(super) fn handle_key(&mut self, text: &str, key: Key) -> VimKeyOutcome {
        let mut mirror = VimMirror::new(text);
        let mut host = self.host_for(&mirror);
        let consumed = {
            let mut ctx = Ctx {
                buf: &mut mirror,
                host: &mut host,
            };
            self.state.handle_key(&mut ctx, key) == KeyResult::Consumed
        };
        self.finish(mirror, host, consumed)
    }

    fn host_for(&self, mirror: &VimMirror) -> VimHostAdapter {
        let line_count = mirror.line_count();
        VimHostAdapter {
            clipboard: self.clipboard.clone(),
            viewport: self
                .viewport
                .unwrap_or((0, line_count.saturating_sub(1))),
            buffer_name: self.buffer_name.clone(),
            ..VimHostAdapter::default()
        }
    }

    fn finish(
        &mut self,
        mirror: VimMirror,
        mut host: VimHostAdapter,
        consumed: bool,
    ) -> VimKeyOutcome {
        if let Some(written) = host.clipboard_write.take() {
            self.clipboard = Some(written.clone());
            host.clipboard_write = Some(written);
        }
        let text = mirror.text;
        self.last_text = Some(text.clone());
        VimKeyOutcome {
            consumed,
            cursor_offset: self.state.cursor_offset(),
            visual_range: self.visual_range(&text),
            summary: self.summary(),
            text,
            effects: host,
        }
    }

    pub(super) fn summary(&self) -> VimModeSummary {
        let mode = self.state.mode();
        VimModeSummary {
            insert: matches!(mode, Mode::Insert | Mode::Replace),
            visual: matches!(mode, Mode::Visual { .. }),
            visual_linewise: matches!(mode, Mode::Visual { kind: VisualKind::Line }),
            cursor_offset: self.state.cursor_offset(),
            cursor_style: if matches!(mode, Mode::Insert | Mode::Replace) {
                VimCursorStyle::Bar
            } else {
                VimCursorStyle::Block
            },
            indicator: mode.indicator(),
            showcmd: self.state.showcmd(),
            command_line: match mode {
                Mode::CommandLine { prompt } => {
                    Some(format!("{prompt}{}", self.state.cmdline.buffer))
                }
                _ => None,
            },
        }
    }

    fn visual_range(&self, text: &str) -> Option<Range<usize>> {
        let (anchor, cursor, kind) = self.state.visual_selection()?;
        visual_range_for(text, anchor, cursor, kind)
    }
}

/// What one engine keypress means for the GPUI editor.
pub(super) struct VimKeyOutcome {
    /// The engine used the key; the host must not process it further.
    pub(super) consumed: bool,
    /// Buffer text after the key (equals the input text when unchanged).
    pub(super) text: String,
    /// Engine cursor as a UTF-8 byte offset into `text`.
    pub(super) cursor_offset: usize,
    /// Selection to show while in visual mode.
    pub(super) visual_range: Option<Range<usize>>,
    pub(super) summary: VimModeSummary,
    pub(super) effects: VimHostAdapter,
}

/// Mode data the status bar needs, independent of vimcore types.
pub(super) struct VimModeSummary {
    pub(super) insert: bool,
    pub(super) visual: bool,
    pub(super) visual_linewise: bool,
    pub(super) cursor_offset: usize,
    pub(super) cursor_style: VimCursorStyle,
    pub(super) indicator: &'static str,
    pub(super) showcmd: String,
    /// Active `:`/`/`/`?` prompt line, ready to display as-is.
    pub(super) command_line: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VimCursorStyle {
    Block,
    Bar,
}

/// Translate a GPUI keystroke into a vimcore key.
pub(super) fn keystroke_to_key(keystroke: &Keystroke) -> Option<Key> {
    let modifiers = VimModifiers {
        control: keystroke.modifiers.control,
        alt: keystroke.modifiers.alt,
        shift: keystroke.modifiers.shift,
        platform: keystroke.modifiers.platform,
    };
    if keystroke.key == "space" {
        return Some(Key {
            modifiers,
            kind: KeyKind::Char(' '),
        });
    }
    if let Some(name) = named_key(&keystroke.key) {
        return Some(Key {
            modifiers,
            kind: KeyKind::Named(name.to_string()),
        });
    }
    // Prefer the platform-resolved character: with shift held, `key` is the
    // printed key ("g") while `key_char` is what was typed ("G"). vimcore
    // canonicalizes plain char keys by dropping shift, so the resolved
    // character must already carry it.
    let key_char = keystroke
        .key_char
        .as_deref()
        .filter(|text| text.chars().count() == 1);
    let mut chars = match key_char {
        Some(text) => text.chars(),
        None => {
            let shifted = if keystroke.modifiers.shift && !keystroke.modifiers.control && !keystroke.modifiers.alt && !keystroke.modifiers.platform {
                keystroke.key.chars().next().map(shifted_char)
            } else {
                None
            };
            return match shifted {
                Some(c) => Some(Key {
                    modifiers,
                    kind: KeyKind::Char(c),
                }),
                None => single_char_key(&keystroke.key, modifiers),
            };
        }
    };
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let modifiers = if modifiers.control || modifiers.alt || modifiers.platform {
        modifiers
    } else {
        VimModifiers {
            shift: false,
            ..modifiers
        }
    };
    Some(Key {
        modifiers,
        kind: KeyKind::Char(c),
    })
}

fn single_char_key(key: &str, modifiers: VimModifiers) -> Option<Key> {
    let mut chars = key.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    Some(Key {
        modifiers,
        kind: KeyKind::Char(c),
    })
}

/// GPUI key names → the lowercase names vimcore's tables use.
fn named_key(key: &str) -> Option<&'static str> {
    Some(match key.to_ascii_lowercase().as_str() {
        "escape" | "esc" => "escape",
        "enter" => "enter",
        "backspace" => "backspace",
        "tab" => "tab",
        "left" | "arrowleft" => "left",
        "right" | "arrowright" => "right",
        "up" | "arrowup" => "up",
        "down" | "arrowdown" => "down",
        "home" => "home",
        "end" => "end",
        "pageup" => "pageup",
        "pagedown" => "pagedown",
        "delete" => "delete",
        _ => return None,
    })
}

/// The text the host editor would place for a key the engine declined in
/// insert/replace mode: the printable character, or a newline for Enter.
pub(super) fn host_text_for_key(key: &Key) -> Option<String> {
    key.printable_char().map(|c| c.to_string()).or_else(|| {
        matches!(&key.kind, KeyKind::Named(name) if name == "enter").then(|| "\n".to_string())
    })
}

/// In insert/replace mode, modifier chords stay with the host editor
/// (Ctrl-r redo, Ctrl-a select all, ...) exactly as before vimcore: only
/// plain keys, Escape, navigation and editing keys reach the engine.
pub(super) fn insert_mode_chord_passthrough(insert: bool, keystroke: &Keystroke) -> bool {
    insert
        && (keystroke.modifiers.control
            || keystroke.modifiers.alt
            || keystroke.modifiers.platform)
}

/// Shift fallback for platforms that do not resolve `key_char`.
fn shifted_char(c: char) -> char {
    match c {
        'a'..='z' => c.to_ascii_uppercase(),
        '1' => '!',
        '2' => '@',
        '3' => '#',
        '4' => '$',
        '5' => '%',
        '6' => '^',
        '7' => '&',
        '8' => '*',
        '9' => '(',
        '0' => ')',
        '-' => '_',
        '=' => '+',
        '[' => '{',
        ']' => '}',
        '\\' => '|',
        ';' => ':',
        '\'' => '"',
        ',' => '<',
        '.' => '>',
        '/' => '?',
        '`' => '~',
        _ => c,
    }
}

/// Minimal single-range diff: the byte range of `old` to replace and the
/// replacement text. Both ends are char boundaries.
pub(super) fn text_diff(old: &str, new: &str) -> Option<(Range<usize>, String)> {
    if old == new {
        return None;
    }
    let old_bytes = old.as_bytes();
    let new_bytes = new.as_bytes();
    let mut prefix = 0;
    while prefix < old_bytes.len()
        && prefix < new_bytes.len()
        && old_bytes[prefix] == new_bytes[prefix]
    {
        prefix += 1;
    }
    while prefix > 0 && (!old.is_char_boundary(prefix) || !new.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let mut suffix = 0;
    while suffix < old_bytes.len() - prefix
        && suffix < new_bytes.len() - prefix
        && old_bytes[old_bytes.len() - 1 - suffix] == new_bytes[new_bytes.len() - 1 - suffix]
    {
        suffix += 1;
    }
    while suffix > 0
        && (!old.is_char_boundary(old_bytes.len() - suffix)
            || !new.is_char_boundary(new_bytes.len() - suffix))
    {
        suffix -= 1;
    }
    Some((
        prefix..old_bytes.len() - suffix,
        new[prefix..new_bytes.len() - suffix].to_string(),
    ))
}

/// Byte offset → GPUI `Position` (line, char column).
pub(super) fn byte_offset_to_position(text: &str, offset: usize) -> Position {
    let offset = floor_char_boundary(text, offset);
    let before = &text[..offset];
    let line = before.matches('\n').count();
    let line_start = before.rfind('\n').map(|index| index + 1).unwrap_or(0);
    let character = text[line_start..offset].chars().count();
    Position::new(line as u32, character as u32)
}

/// GPUI `Position` (line, char column) → byte offset.
pub(super) fn position_to_byte_offset(text: &str, position: Position) -> usize {
    let mut line_start = 0;
    for _ in 0..position.line {
        let Some(newline) = text[line_start..].find('\n') else {
            return text.len();
        };
        line_start += newline + 1;
    }
    let line_end = text[line_start..]
        .find('\n')
        .map(|index| line_start + index)
        .unwrap_or(text.len());
    let line_text = &text[line_start..line_end];
    let within_line = line_text
        .char_indices()
        .nth(position.character as usize)
        .map(|(byte, _)| byte)
        .unwrap_or(line_text.len());
    line_start + within_line
}

fn floor_char_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// Vim's inclusive visual selection as a byte range for the editor.
pub(super) fn visual_range_for(
    text: &str,
    anchor: usize,
    cursor: usize,
    kind: VisualKind,
) -> Option<Range<usize>> {
    let anchor = floor_char_boundary(text, anchor);
    let cursor = floor_char_boundary(text, cursor);
    let (start, end) = if anchor <= cursor {
        (anchor, cursor)
    } else {
        (cursor, anchor)
    };
    match kind {
        VisualKind::Line => {
            let mut start = line_start_of(text, start);
            let end_line_start = line_start_of(text, end);
            let end = text[end_line_start..]
                .find('\n')
                .map(|index| end_line_start + index + 1)
                .unwrap_or(text.len());
            if start == text.len() && text.ends_with('\n') {
                start -= 1;
            }
            Some(start..end)
        }
        VisualKind::Char => Some(start..inclusive_end(text, end)),
        VisualKind::Block => None,
    }
}

fn inclusive_end(text: &str, offset: usize) -> usize {
    text.get(offset..)
        .and_then(|rest| rest.chars().next())
        .map(|c| offset + c.len_utf8())
        .unwrap_or(text.len())
}

fn line_start_of(text: &str, offset: usize) -> usize {
    text[..floor_char_boundary(text, offset)]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0)
}

/// User Vim configuration, if present (`~/.vimcorerc`).
fn vimrc_text() -> Option<String> {
    let home = directories::UserDirs::new()?.home_dir().to_path_buf();
    std::fs::read_to_string(home.join(".vimcorerc")).ok()
}

/// Host side effects collected during one keypress, applied by the caller
/// once the engine call returns.
#[derive(Default)]
pub(super) struct VimHostAdapter {
    clipboard: Option<String>,
    pub(super) clipboard_write: Option<String>,
    pub(super) undo_requests: usize,
    pub(super) redo_requests: usize,
    pub(super) save_requests: usize,
    pub(super) close_requests: usize,
    pub(super) scroll_to_line: Option<(usize, ScrollAnchor)>,
    pub(super) scroll_lines: Option<i32>,
    pub(super) status_message: Option<String>,
    buffer_name: String,
    viewport: (usize, usize),
}

impl VimHost for VimHostAdapter {
    fn viewport(&self) -> (usize, usize) {
        self.viewport
    }

    fn scroll_to_line(&mut self, line: usize) {
        self.scroll_to_line = Some((line, ScrollAnchor::Cursor));
    }

    fn scroll_to_line_anchored(&mut self, line: usize, anchor: ScrollAnchor) {
        self.scroll_to_line = Some((line, anchor));
    }

    fn scroll_lines(&mut self, lines: i32) {
        self.scroll_lines = Some(lines);
    }

    fn clipboard_write(&mut self, text: &str) {
        self.clipboard_write = Some(text.to_string());
    }

    fn clipboard_read(&self) -> Option<String> {
        self.clipboard.clone()
    }

    fn set_search_highlights(
        &mut self,
        _matches: &[Range<usize>],
        _current: Option<Range<usize>>,
    ) {
        // The gpui editor exposes no arbitrary highlight-range API; the
        // cursor landing on the match is the visible feedback for now.
    }

    fn begin_undo_group(&mut self, _id: u64, _cursor_offset: usize) {
        // The editor's native undo stack stays authoritative: every key is
        // flushed as one `replace`, so it already yields one undo entry.
        // Merging whole insert sessions needs an editor-side transaction API.
    }

    fn save(&mut self) {
        self.save_requests += 1;
    }

    fn request_close(&mut self) {
        self.close_requests += 1;
    }

    fn request_close_forced(&mut self, _forced: bool) {
        // Route both through the safe close path: `:q!` must never discard
        // unsaved work without the app's confirmation dialog.
        self.close_requests += 1;
    }

    fn status_message(&mut self, message: &str) {
        self.status_message = Some(message.to_string());
    }

    fn buffer_name(&self) -> &str {
        &self.buffer_name
    }

    fn undo(&mut self) -> Option<usize> {
        self.undo_requests += 1;
        None
    }

    fn redo(&mut self) -> Option<usize> {
        self.redo_requests += 1;
        None
    }
}

/// Text mirror handed to the engine for one keypress. Owning the text keeps
/// the buffer and host borrows disjoint, which `Ctx` requires.
struct VimMirror {
    text: String,
}

impl VimMirror {
    fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
        }
    }
}

impl VimBuffer for VimMirror {
    fn len(&self) -> usize {
        self.text.len()
    }

    fn line_count(&self) -> usize {
        if self.text.is_empty() {
            1
        } else if self.text.ends_with('\n') {
            self.text.split('\n').count() - 1
        } else {
            self.text.split('\n').count()
        }
    }

    fn char_at(&self, offset: usize) -> Option<char> {
        if offset > self.text.len() || !self.text.is_char_boundary(offset) {
            return None;
        }
        self.text[offset..].chars().next()
    }

    fn prev_char_offset(&self, offset: usize) -> Option<usize> {
        if offset == 0 || offset > self.text.len() || !self.text.is_char_boundary(offset) {
            return None;
        }
        self.text[..offset]
            .chars()
            .next_back()
            .map(|c| offset - c.len_utf8())
    }

    fn line_range(&self, line: usize) -> Range<usize> {
        let mut start = 0;
        for (index, part) in self.text.split('\n').enumerate() {
            if index == line {
                let end = if start + part.len() < self.text.len() {
                    start + part.len() + 1
                } else {
                    self.text.len()
                };
                return start..end;
            }
            start += part.len() + 1;
        }
        self.text.len()..self.text.len()
    }

    fn offset_to_line(&self, offset: usize) -> usize {
        let offset = floor_char_boundary(&self.text, offset);
        self.text[..offset].split('\n').count() - 1
    }

    fn slice(&self, range: Range<usize>) -> String {
        self.text.get(range).unwrap_or("").to_string()
    }
}

impl VimBufferMut for VimMirror {
    fn insert_text(&mut self, offset: usize, text: &str) -> bool {
        if offset > self.text.len() || !self.text.is_char_boundary(offset) {
            return false;
        }
        self.text.insert_str(offset, text);
        true
    }

    fn delete_range(&mut self, range: Range<usize>) -> bool {
        if range.start > range.end
            || range.end > self.text.len()
            || !self.text.is_char_boundary(range.start)
            || !self.text.is_char_boundary(range.end)
        {
            return false;
        }
        self.text.replace_range(range, "");
        true
    }

    fn replace_range(&mut self, range: Range<usize>, text: &str) -> bool {
        if range.start > range.end
            || range.end > self.text.len()
            || !self.text.is_char_boundary(range.start)
            || !self.text.is_char_boundary(range.end)
        {
            return false;
        }
        self.text.replace_range(range, text);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Key, KeyKind, Keystroke, Mode, Modifiers, Position, ScrollAnchor, SharedGlobals, VimEngine,
        VimKeyOutcome, VisualKind, byte_offset_to_position, insert_mode_chord_passthrough,
        keystroke_to_key, position_to_byte_offset, text_diff, visual_range_for,
    };

    fn stroke(key: &str) -> Keystroke {
        Keystroke {
            key: key.to_string(),
            ..Keystroke::default()
        }
    }

    #[test]
    fn text_diff_finds_the_minimal_range() {
        assert_eq!(text_diff("same", "same"), None);
        assert_eq!(text_diff("foo bar", "bar"), Some((0..4, String::new())));
        assert_eq!(text_diff("abc", "abXc"), Some((2..2, "X".to_string())));
        assert_eq!(text_diff("aéz", "az"), Some((1..3, String::new())));
        assert_eq!(
            text_diff("hello", "hello world"),
            Some((5..5, " world".to_string()))
        );
        assert_eq!(text_diff("x🎉y", "xy"), Some((1..5, String::new())));
    }

    #[test]
    fn offsets_roundtrip_on_unicode() {
        let text = "aéz\n🎉x\n\nlast";
        for (offset, _) in text
            .char_indices()
            .chain(std::iter::once((text.len(), '\0')))
        {
            let position = byte_offset_to_position(text, offset);
            assert_eq!(
                position_to_byte_offset(text, position),
                offset,
                "offset {offset}"
            );
        }
        // Mid-character offsets floor instead of panicking.
        assert_eq!(byte_offset_to_position(text, 2), Position::new(0, 1));
    }

    #[test]
    fn keystrokes_translate_to_vim_keys() {
        assert_eq!(
            keystroke_to_key(&stroke("escape")).unwrap().kind,
            KeyKind::Named("escape".into())
        );
        assert_eq!(
            keystroke_to_key(&stroke("esc")).unwrap().kind,
            KeyKind::Named("escape".into())
        );
        assert_eq!(
            keystroke_to_key(&stroke("arrowleft")).unwrap().kind,
            KeyKind::Named("left".into())
        );
        for direction in ["left", "right", "up", "down"] {
            assert_eq!(
                keystroke_to_key(&stroke(direction)).unwrap().kind,
                KeyKind::Named(direction.into())
            );
        }
        for (key, direction) in [
            ("ArrowLeft", "left"),
            ("ArrowRight", "right"),
            ("ArrowUp", "up"),
            ("ArrowDown", "down"),
        ] {
            assert_eq!(
                keystroke_to_key(&stroke(key)).unwrap().kind,
                KeyKind::Named(direction.into())
            );
        }
        assert_eq!(
            keystroke_to_key(&stroke("space")).unwrap().kind,
            KeyKind::Char(' ')
        );
        assert_eq!(
            keystroke_to_key(&stroke("a")).unwrap().kind,
            KeyKind::Char('a')
        );

        let shifted = Keystroke {
            key: "g".into(),
            key_char: Some("G".into()),
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            },
        };
        let key = keystroke_to_key(&shifted).unwrap();
        assert_eq!(key.kind, KeyKind::Char('G'));
        assert!(!key.modifiers.shift);

        let ctrl_r = Keystroke {
            key: "r".into(),
            modifiers: Modifiers {
                control: true,
                ..Default::default()
            },
            ..Keystroke::default()
        };
        let key = keystroke_to_key(&ctrl_r).unwrap();
        assert_eq!(key.kind, KeyKind::Char('r'));
        assert!(key.modifiers.control);
    }

    #[test]
    fn visual_range_is_inclusive_and_linewise_expands() {
        let text = "one\ntwo\nthree";
        assert_eq!(visual_range_for(text, 0, 1, VisualKind::Char), Some(0..2));
        assert_eq!(visual_range_for(text, 1, 0, VisualKind::Char), Some(0..2));
        assert_eq!(visual_range_for(text, 0, 4, VisualKind::Line), Some(0..8));
        assert_eq!(visual_range_for(text, 4, 0, VisualKind::Line), Some(0..8));
        assert_eq!(visual_range_for(text, 3, 3, VisualKind::Char), Some(3..4));
        assert_eq!(visual_range_for(text, 12, 12, VisualKind::Char), Some(12..13));
    }

    #[test]
    fn visual_range_normalizes_unicode_character_boundaries() {
        let text = "aéz";
        assert_eq!(visual_range_for(text, 1, 1, VisualKind::Char), Some(1..3));
        assert_eq!(visual_range_for(text, 2, 2, VisualKind::Char), Some(1..3));
    }

    #[test]
    fn linewise_visual_range_covers_empty_and_final_lines() {
        assert_eq!(
            visual_range_for("one\n\ntwo", 4, 4, VisualKind::Line),
            Some(4..5)
        );
        assert_eq!(
            visual_range_for("one\ntwo", 4, 4, VisualKind::Line),
            Some(4..7)
        );
        assert_eq!(visual_range_for("one\n", 4, 4, VisualKind::Line), Some(3..4));
        assert_eq!(visual_range_for("", 0, 0, VisualKind::Line), Some(0..0));
    }

    #[test]
    fn blockwise_visual_does_not_produce_a_linear_range() {
        assert_eq!(visual_range_for("one\ntwo", 0, 5, VisualKind::Block), None);
    }

    #[test]
    fn cursor_style_tracks_normal_insert_replace_and_visual_modes() {
        let mut s = Session::new("abc");
        assert_eq!(s.engine.summary().cursor_style, super::VimCursorStyle::Block);

        s.feed("i");
        assert_eq!(s.last().summary.cursor_style, super::VimCursorStyle::Bar);
        s.feed_key(Key::escape());
        assert_eq!(s.last().summary.cursor_style, super::VimCursorStyle::Block);

        s.feed("R");
        assert_eq!(s.last().summary.cursor_style, super::VimCursorStyle::Bar);
        s.feed_key(Key::escape());
        assert_eq!(s.last().summary.cursor_style, super::VimCursorStyle::Block);

        s.feed("v");
        assert!(s.last().summary.visual);
        assert_eq!(s.last().summary.cursor_style, super::VimCursorStyle::Block);
        assert!(s.last().visual_range.is_some());
        s.feed("l");
        assert_eq!(s.last().summary.cursor_offset, 1);
        assert!(s.last().visual_range.is_some());

        s.feed_key(Key::escape());
        s.feed("V");
        assert!(s.last().summary.visual_linewise);
        assert_eq!(s.last().summary.cursor_style, super::VimCursorStyle::Block);
    }

    #[test]
    fn translated_escape_keystrokes_exit_insert_and_visual_modes() {
        let mut s = Session::new("abc");
        for escape in ["escape", "esc"] {
            s.feed("i");
            assert!(s.last().summary.insert);
            s.feed_key(keystroke_to_key(&stroke(escape)).unwrap());
            assert!(!s.last().summary.insert);

            s.feed("v");
            assert!(s.last().summary.visual);
            s.feed_key(keystroke_to_key(&stroke(escape)).unwrap());
            assert!(!s.last().summary.visual);
        }
    }

    #[test]
    fn engine_executes_an_operator_over_the_mirror() {
        let mut engine = VimEngine::new(&SharedGlobals::default());
        engine.sync_cursor("foo bar", 0);
        let outcome = engine.handle_key("foo bar", Key::char('d'));
        assert!(outcome.consumed);
        assert_eq!(outcome.text, "foo bar");
        let outcome = engine.handle_key("foo bar", Key::char('w'));
        assert!(outcome.consumed);
        assert_eq!(outcome.text, "bar");
        assert_eq!(outcome.cursor_offset, 0);
    }

    #[test]
    fn insert_mode_declines_printable_keys_to_the_host() {
        let mut engine = VimEngine::new(&SharedGlobals::default());
        engine.sync_cursor("abc", 0);
        assert!(engine.handle_key("abc", Key::char('i')).consumed);
        let outcome = engine.handle_key("abc", Key::char('x'));
        assert!(!outcome.consumed);
        assert!(outcome.summary.insert);
        assert_eq!(outcome.text, "abc");
    }

    #[test]
    fn unicode_edits_stay_on_char_boundaries() {
        let mut engine = VimEngine::new(&SharedGlobals::default());
        engine.sync_cursor("aé🎉z", 1);
        let outcome = engine.handle_key("aé🎉z", Key::char('x'));
        assert_eq!(outcome.text, "a🎉z");
        let (range, replacement) = text_diff("aé🎉z", &outcome.text).unwrap();
        assert_eq!(range, 1..3);
        assert_eq!(replacement, "");
    }

    /// Drives the engine like the GPUI integration does: re-seed the cursor
    /// from the host before every key and let the host place text the engine
    /// declines in insert mode.
    struct Session {
        engine: VimEngine,
        text: String,
        cursor: usize,
        last: Option<VimKeyOutcome>,
    }

    impl Session {
        fn new(text: &str) -> Self {
            Self {
                engine: VimEngine::new(&SharedGlobals::default()),
                text: text.to_string(),
                cursor: 0,
                last: None,
            }
        }

        fn feed(&mut self, keys: &str) {
            for c in keys.chars() {
                self.feed_key(Key::char(c));
            }
        }

        fn feed_key(&mut self, key: Key) {
            self.engine.prepare_key(&self.text, self.cursor);
            let printable = key.printable_char();
            let named_enter =
                matches!(&key.kind, KeyKind::Named(name) if name.as_str() == "enter");
            let mut outcome = self.engine.handle_key(&self.text, key);
            if outcome.consumed {
                self.text = outcome.text.clone();
                self.cursor = outcome.cursor_offset;
            } else if outcome.summary.insert {
                let placed = printable
                    .map(|c| c.to_string())
                    .or_else(|| named_enter.then(|| "\n".to_string()));
                if let Some(text) = placed {
                    outcome = self.engine.insert_text(&outcome.text, &text);
                    self.text = outcome.text.clone();
                    self.cursor = outcome.cursor_offset;
                }
            }
            self.last = Some(outcome);
        }

        fn last(&self) -> &VimKeyOutcome {
            self.last.as_ref().expect("a key was fed")
        }

        fn mode(&self) -> Mode {
            self.engine.state.mode()
        }
    }

    #[test]
    fn normal_mode_motions_and_counts() {
        let mut s = Session::new("one two\nthree four\nfive");
        s.feed("w");
        assert_eq!(s.cursor, 4);
        s.feed("2w");
        assert_eq!(s.cursor, 14);
        s.feed("b");
        assert_eq!(s.cursor, 8);
        s.feed("e");
        assert_eq!(s.cursor, 12);
        s.feed("ge");
        assert_eq!(s.cursor, 6);
        s.feed("$");
        assert_eq!(s.cursor, 6);
        s.feed("0");
        assert_eq!(s.cursor, 0);
        s.feed("G");
        assert_eq!(s.cursor, 19);
        s.feed("gg");
        assert_eq!(s.cursor, 0);
        s.feed("j");
        assert_eq!(s.cursor, 8);
        s.feed_key(Key::named("right"));
        assert_eq!(s.cursor, 9);
        s.feed_key(Key::named("left"));
        assert_eq!(s.cursor, 8);

        let mut s = Session::new("  indented");
        s.feed("$");
        assert_eq!(s.cursor, 9);
        s.feed("^");
        assert_eq!(s.cursor, 2);

        let mut s = Session::new("if (x) {\n  y();\n}");
        s.feed("%");
        assert_eq!(s.cursor, 5);
        s.feed("%");
        assert_eq!(s.cursor, 3);
    }

    #[test]
    fn normal_mode_operators() {
        let mut s = Session::new("foo bar baz");
        s.feed("dw");
        assert_eq!(s.text, "bar baz");

        let mut s = Session::new("foo bar baz");
        s.feed("de");
        assert_eq!(s.text, " bar baz");

        let mut s = Session::new("one\ntwo\nthree");
        s.feed("dd");
        assert_eq!(s.text, "two\nthree");

        let mut s = Session::new("one\ntwo\nthree");
        s.feed("2dd");
        assert_eq!(s.text, "three");

        let mut s = Session::new("foo bar");
        s.feed("cw");
        assert!(matches!(s.mode(), Mode::Insert));
        s.feed("baz");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "baz bar");

        let mut s = Session::new("hello world");
        s.feed("C");
        s.feed("bye");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "bye");
    }

    #[test]
    fn normal_mode_edits_and_registers() {
        let mut s = Session::new("abcdef");
        s.feed("x");
        assert_eq!(s.text, "bcdef");
        s.feed("2x");
        assert_eq!(s.text, "def");

        let mut s = Session::new("abc");
        s.feed("lX");
        assert_eq!(s.text, "bc");

        let mut s = Session::new("abc");
        s.feed("s");
        s.feed("z");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "zbc");

        let mut s = Session::new("one\ntwo");
        s.feed("S");
        s.feed("x");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "x\ntwo");

        let mut s = Session::new("hello");
        s.feed("lD");
        assert_eq!(s.text, "h");

        let mut s = Session::new("ab");
        s.feed("YP");
        assert_eq!(s.text, "ab\nab");

        let mut s = Session::new("abc");
        s.feed("rz");
        assert_eq!(s.text, "zbc");

        let mut s = Session::new("one\ntwo");
        s.feed("J");
        assert_eq!(s.text, "one two");

        let mut s = Session::new("one\ntwo");
        s.feed(">>");
        assert_eq!(s.text, "    one\ntwo");
        s.feed("<<");
        assert_eq!(s.text, "one\ntwo");

        let mut s = Session::new("ab");
        s.feed("xp");
        assert_eq!(s.text, "ba");

        let mut s = Session::new("one\ntwo\nthree");
        s.feed("yy");
        s.feed("p");
        assert_eq!(s.text, "one\none\ntwo\nthree");

        let mut s = Session::new("one\ntwo");
        s.feed("\"ayy");
        s.feed("\"ap");
        assert_eq!(s.text, "one\none\ntwo");

        let mut s = Session::new("one\ntwo\nthree");
        s.feed("dd\"1p");
        assert_eq!(s.text, "two\none\nthree");
    }

    #[test]
    fn find_motions_repeat_and_count() {
        let mut s = Session::new("a-b-a-b-a");
        s.feed("fa");
        assert_eq!(s.cursor, 4);
        s.feed(";");
        assert_eq!(s.cursor, 8);
        s.feed(",");
        assert_eq!(s.cursor, 4);
        s.feed("ta");
        assert_eq!(s.cursor, 7);
        s.feed("Fa");
        assert_eq!(s.cursor, 4);
        s.feed("0");
        s.feed("2fa");
        assert_eq!(s.cursor, 8);
        s.feed("2T-");
        assert_eq!(s.cursor, 6);
    }

    #[test]
    fn visual_mode_operators() {
        let mut s = Session::new("abcdef");
        s.feed("vl");
        assert!(matches!(s.mode(), Mode::Visual { .. }));
        s.feed("d");
        assert_eq!(s.text, "cdef");

        let mut s = Session::new("one\ntwo\nthree");
        s.feed("Vj");
        s.feed("d");
        assert_eq!(s.text, "three");

        let mut s = Session::new("abc");
        s.feed("vly");
        s.feed("$p");
        assert_eq!(s.text, "abcab");

        let mut s = Session::new("abcdef");
        s.feed("vllc");
        s.feed("z");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "zdef");

        let mut s = Session::new("one\ntwo");
        s.feed("V>");
        assert_eq!(s.text, "    one\ntwo");

        let mut s = Session::new("one\ntwo");
        s.feed("Vj>");
        assert_eq!(s.text, "    one\n    two");
    }

    #[test]
    fn insert_mode_transitions() {
        let mut s = Session::new("bc");
        s.feed("ia");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "abc");

        let mut s = Session::new("bc");
        s.feed("ax");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "bxc");

        let mut s = Session::new("bc");
        s.feed("Ax");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "bcx");

        let mut s = Session::new("bc");
        s.feed("ox");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "bc\nx");

        let mut s = Session::new("bc");
        s.feed("Ox");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "x\nbc");

        let mut s = Session::new("  bc");
        s.feed("Ix");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "  xbc");
    }

    #[test]
    fn undo_and_redo_are_requested_from_the_host() {
        let mut engine = VimEngine::new(&SharedGlobals::default());
        engine.sync_cursor("abc", 0);
        engine.handle_key("abc", Key::char('x'));
        engine.sync_cursor("bc", 0);
        let outcome = engine.handle_key("bc", Key::char('u'));
        assert_eq!(outcome.effects.undo_requests, 1);
        let outcome = engine.handle_key("bc", Key::ctrl_char('r'));
        assert_eq!(outcome.effects.redo_requests, 1);
    }

    #[test]
    fn replace_mode_overwrites_characters() {
        let mut s = Session::new("abc");
        s.feed("Rxy");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "xyc");
    }

    #[test]
    fn insert_mode_editing_keys() {
        // Backspace deletes the previous character, including multibyte ones.
        let mut s = Session::new("");
        s.feed("iHé");
        s.feed_key(Key::backspace());
        assert_eq!(s.text, "H");

        // Left arrow repositions the cursor for the next typed character.
        let mut s = Session::new("");
        s.feed("iab");
        s.feed_key(Key::named("left"));
        s.feed("x");
        assert_eq!(s.text, "axb");

        // Delete removes the character under the cursor.
        let mut s = Session::new("");
        s.feed("iab");
        s.feed_key(Key::named("left"));
        s.feed_key(Key::named("delete"));
        assert_eq!(s.text, "a");

        // Enter splits the line.
        let mut s = Session::new("");
        s.feed("ia");
        s.feed_key(Key::enter());
        s.feed("b");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "a\nb");
    }

    #[test]
    fn typed_text_repeats_with_dot() {
        let mut s = Session::new("x");
        s.feed("ia");
        s.feed_key(Key::escape());
        s.feed(".");
        assert_eq!(s.text, "aax");
    }

    #[test]
    fn unicode_paragraph_roundtrip() {
        let mut s = Session::new("x");
        s.feed("iHéllo 🎉");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "Héllo 🎉x");
    }

    #[test]
    fn insert_mode_chords_stay_with_the_host() {
        let ctrl_r = Keystroke {
            key: "r".into(),
            modifiers: Modifiers {
                control: true,
                ..Default::default()
            },
            ..Keystroke::default()
        };
        assert!(insert_mode_chord_passthrough(true, &ctrl_r));
        assert!(!insert_mode_chord_passthrough(false, &ctrl_r));
        assert!(!insert_mode_chord_passthrough(true, &stroke("a")));
    }

    #[test]
    fn host_services_record_effects() {
        let mut s = Session::new("one\ntwo\nthree");
        s.feed("zz");
        assert_eq!(
            s.last().effects.scroll_to_line,
            Some((0, ScrollAnchor::Center))
        );

        let mut s = Session::new("one\ntwo\nthree");
        s.feed_key(Key::ctrl_char('e'));
        assert_eq!(s.last().effects.scroll_lines, Some(1));

        let mut s = Session::new("0\n1\n2\n3\n4\n5\n6");
        s.engine.set_viewport(Some((3, 5)));
        s.feed("L");
        assert_eq!(s.cursor, s.text.find("5").unwrap());

        let mut s = Session::new("abc");
        s.engine.set_buffer_name("test.yaml".into());
        s.feed(":w");
        s.feed_key(Key::enter());
        assert_eq!(s.last().effects.save_requests, 1);

        let mut s = Session::new("abc");
        s.feed(":q");
        s.feed_key(Key::enter());
        assert_eq!(s.last().effects.close_requests, 1);
    }

    #[test]
    fn command_line_edits_and_reports_errors() {
        let mut s = Session::new("abc");
        s.feed(":");
        assert_eq!(s.last().summary.command_line.as_deref(), Some(":"));
        s.feed("s/b/X/");
        assert_eq!(s.last().summary.command_line.as_deref(), Some(":s/b/X/"));
        s.feed_key(Key::enter());
        assert_eq!(s.text, "aXc");

        let mut s = Session::new("abc");
        s.feed(":bogus");
        s.feed_key(Key::enter());
        assert!(s.last().effects.status_message.is_some());
    }

    #[test]
    fn clipboard_register_reads_host_clipboard() {
        let mut s = Session::new("abc");
        s.engine.set_clipboard_read(Some("ZZ".into()));
        s.feed("\"+p");
        assert_eq!(s.text, "aZZbc");
    }

    #[test]
    fn text_objects_search_marks_and_macros() {
        // Text objects.
        let mut s = Session::new("foo bar baz");
        s.feed("diw");
        assert_eq!(s.text, " bar baz");

        let mut s = Session::new("say \"hi there\" now");
        s.feed("f\"");
        s.feed("ci\"");
        s.feed("bye");
        s.feed_key(Key::escape());
        assert_eq!(s.text, "say \"bye\" now");

        // Search and repeat.
        let mut s = Session::new("one two one two");
        s.feed("/two");
        s.feed_key(Key::enter());
        assert_eq!(s.cursor, 4);
        s.feed("n");
        assert_eq!(s.cursor, 12);
        s.feed("N");
        assert_eq!(s.cursor, 4);

        // Marks.
        let mut s = Session::new("one two");
        s.feed("ma");
        s.feed("$");
        s.feed("'a");
        assert_eq!(s.cursor, 0);

        // Macros.
        let mut s = Session::new("ab\ncd");
        s.feed("qaxq");
        s.feed("j");
        s.feed("@a");
        assert_eq!(s.text, "b\nd");
    }

    #[test]
    fn registers_are_shared_between_engines() {
        let globals = SharedGlobals::default();
        let mut first = VimEngine::new(&globals);
        first.prepare_key("one", 0);
        first.handle_key("one", Key::char('y'));
        first.handle_key("one", Key::char('y'));

        let mut second = VimEngine::new(&globals);
        second.prepare_key("two", 0);
        let outcome = second.handle_key("two", Key::char('p'));
        assert_eq!(outcome.text, "two\none\n");
    }
}
