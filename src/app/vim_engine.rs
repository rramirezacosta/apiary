//! vimcore-backed Vim engine.
//!
//! vimcore is host-agnostic, so this module adapts the GPUI editor text to
//! `VimBuffer`/`VimBufferMut` and collects host side effects for the caller
//! to apply.

use std::{borrow::Cow, ops::Range};

use unicode_width::UnicodeWidthChar;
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
    /// Fingerprint of the text the engine last saw, to detect host-side
    /// changes without cloning the document.
    last_text: Option<(usize, u64)>,
    viewport: Option<(usize, usize)>,
    columns: usize,
    buffer_name: String,
    /// `vimcore` options as of the last key, cached because `summary()` only
    /// has `&self` while vimcore exposes options through `options_mut()`.
    options: VimOptions,
    /// Cursor hints for host history steps (see `set_history_hints`).
    undo_hints: Vec<usize>,
    redo_hints: Vec<usize>,
    history_fallback: usize,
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
            // Mappings can create ambiguous prefixes (e.g. insert `jk`);
            // `vim_keys` arms the 'timeoutlen' flush for those.
        }
        let options = VimOptions::from_options(state.options_mut());
        Self {
            state,
            clipboard: None,
            last_text: None,
            viewport: None,
            columns: 80,
            buffer_name: String::new(),
            options,
            undo_hints: Vec::new(),
            redo_hints: Vec::new(),
            history_fallback: 0,
        }
    }

    /// Seed engine options from the editor so `:set` starts from what the
    /// user sees (gutter on/off, tab width).
    pub(super) fn configure(&mut self, line_numbers: bool, tabstop: usize) {
        let options = self.state.options_mut();
        options.number = line_numbers;
        options.tabstop = tabstop.max(1);
        options.shiftwidth = tabstop.max(1);
        self.options = VimOptions::from_options(options);
    }

    /// Adopt the host's visible line range for scroll motions (`H`/`M`/`L`,
    /// `C-d`, `zz`, ...). `None` means the whole buffer is visible.
    pub(super) fn set_viewport(&mut self, viewport: Option<(usize, usize)>) {
        self.viewport = viewport;
    }

    /// Text width in display columns, for the screen-row motions (`gj`,
    /// `gk`, `gm`).
    pub(super) fn set_columns(&mut self, columns: usize) {
        self.columns = columns.max(1);
    }

    /// Cursor hints for the next `u` / `<C-r>`: the cursors the host's native
    /// undo entries will restore, newest first, plus a fallback for an empty
    /// stack (the engine cursor itself).
    pub(super) fn set_history_hints(
        &mut self,
        undo: Vec<usize>,
        redo: Vec<usize>,
        fallback: usize,
    ) {
        self.undo_hints = undo;
        self.redo_hints = redo;
        self.history_fallback = fallback;
    }

    /// Keep `:set number` in sync with the gutter setting.
    pub(super) fn set_number(&mut self, number: bool) {
        let options = self.state.options_mut();
        options.number = number;
        self.options.number = number;
    }

    /// Re-read `~/.vimcorerc` onto this engine (Vim mode toggled on).
    pub(super) fn reload_config(&mut self) {
        if let Some(text) = vimrc_text() {
            let config = vimcore::config::parse(&text);
            self.state.apply_config(&config);
        }
    }

    /// True while an ambiguous mapping prefix is waiting for more keys.
    pub(super) fn has_pending_prefix(&self) -> bool {
        self.state.has_pending_prefix()
    }

    /// Discard held mapping keys without replaying them (focus lost, mode
    /// switched, document changed).
    pub(super) fn drop_pending_prefix(&mut self) {
        self.state.drop_pending_prefix();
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
        let fingerprint = text_fingerprint(text);
        let host_moved =
            cursor_offset != self.state.cursor_offset() || self.last_text != Some(fingerprint);
        if !insert || host_moved {
            self.sync_cursor(text, cursor_offset);
        }
        self.last_text = Some(fingerprint);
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

    /// Flush keys held for an ambiguous mapping when `'timeoutlen'` expires.
    /// Declined insert-mode printables are placed through the insert
    /// pipeline, exactly like the normal key path.
    pub(super) fn pending_timeout(&mut self, text: &str) -> VimKeyOutcome {
        let mut mirror = VimMirror::new(text);
        let mut host = self.host_for(&mirror);
        let consumed = {
            let mut ctx = Ctx {
                buf: &mut mirror,
                host: &mut host,
            };
            let result = self.state.pending_timeout(&mut ctx);
            if result == KeyResult::Unknown {
                for character in self.state.take_pending_unknown_chars() {
                    self.state
                        .insert_text_at_cursor(&mut ctx, &character.to_string());
                }
            }
            result == KeyResult::Consumed
        };
        self.finish(mirror, host, consumed)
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
            viewport: self.viewport.unwrap_or((0, line_count.saturating_sub(1))),
            columns: self.columns,
            buffer_name: self.buffer_name.clone(),
            undo_hints: self.undo_hints.clone(),
            redo_hints: self.redo_hints.clone(),
            history_fallback: self.history_fallback,
            ..VimHostAdapter::default()
        }
    }

    fn finish(
        &mut self,
        mirror: VimMirror<'_>,
        mut host: VimHostAdapter,
        consumed: bool,
    ) -> VimKeyOutcome {
        if let Some(written) = host.clipboard_write.take() {
            self.clipboard = Some(written.clone());
            host.clipboard_write = Some(written);
        }
        let was_modified = matches!(mirror.text, Cow::Owned(_));
        let text = mirror.text.into_owned();
        if was_modified || self.last_text.is_none() {
            self.last_text = Some(text_fingerprint(&text));
        }
        self.options = VimOptions::from_options(self.state.options_mut());
        VimKeyOutcome {
            consumed,
            cursor_offset: self.state.cursor_offset(),
            visual_range: self.visual_range(&text),
            visual: self.visual_state(),
            summary: self.summary(),
            text,
            effects: host,
        }
    }

    pub(super) fn summary(&self) -> VimModeSummary {
        let mode = self.state.mode();
        let pending_prefix = self
            .state
            .pending_prefix_keys()
            .iter()
            .map(|key| key.notation())
            .collect::<String>();
        let (command_line, command_line_cursor) = match mode {
            Mode::CommandLine { prompt } => {
                let prefix = format!("{prompt}");
                (
                    Some(format!("{prefix}{}", self.state.cmdline.buffer)),
                    Some(prefix.len() + self.state.cmdline.cursor),
                )
            }
            _ => (None, None),
        };
        VimModeSummary {
            insert: matches!(mode, Mode::Insert | Mode::Replace),
            replace: matches!(mode, Mode::Replace),
            visual: matches!(mode, Mode::Visual { .. }),
            cursor_offset: self.state.cursor_offset(),
            cursor_style: match mode {
                Mode::Insert => VimCursorStyle::Bar,
                Mode::Replace => VimCursorStyle::Underline,
                _ => VimCursorStyle::Block,
            },
            indicator: mode.indicator(),
            showcmd: self.state.showcmd(),
            pending_prefix,
            macro_recording: self.state.macro_recording(),
            command_line,
            command_line_cursor,
            options: self.options,
        }
    }

    pub(super) fn visual_range(&self, text: &str) -> Option<Range<usize>> {
        let (anchor, cursor, kind) = self.state.visual_selection()?;
        visual_range_for(text, anchor, cursor, kind)
    }

    /// Move the visual head to `offset`, keeping the anchor (mouse drag).
    pub(super) fn extend_visual_to(&mut self, text: &str, offset: usize) {
        let mirror = VimMirror::new(text);
        match self.state.visual_selection() {
            Some((anchor, _, _)) => self.state.set_visual_range(&mirror, anchor, offset),
            None => self.state.set_cursor_offset(&mirror, offset),
        }
    }

    /// Enter visual (or visual-line) mode around `offset`, like a double or
    /// triple click: the word under the cursor, or the whole line.
    pub(super) fn select_visual(&mut self, text: &str, offset: usize, line: bool) {
        self.sync_cursor(text, offset);
        let key = if line { Key::char('V') } else { Key::char('v') };
        let _ = self.handle_key(text, key);
        let (anchor, end) = if line {
            line_selection_bounds(text, offset)
        } else {
            word_selection_bounds(text, offset)
        };
        let cursor = previous_char_start(text, end)
            .filter(|_| end > anchor)
            .unwrap_or(anchor);
        let mirror = VimMirror::new(text);
        self.state.set_visual_range(&mirror, anchor, cursor);
    }

    pub(super) fn visual_state(&self) -> Option<VimVisualState> {
        let (anchor, cursor, kind) = self.state.visual_selection()?;
        Some(VimVisualState {
            anchor,
            cursor,
            kind: match kind {
                VisualKind::Char => VimVisualKind::Char,
                VisualKind::Line => VimVisualKind::Line,
                VisualKind::Block => VimVisualKind::Block,
            },
        })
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
    /// Selection to show while in visual mode (character/line kinds).
    pub(super) visual_range: Option<Range<usize>>,
    /// Raw visual state, including blockwise, which needs host-side ranges.
    pub(super) visual: Option<VimVisualState>,
    pub(super) summary: VimModeSummary,
    pub(super) effects: VimHostAdapter,
}

/// Mode data the status bar needs, independent of vimcore types.
pub(super) struct VimModeSummary {
    pub(super) insert: bool,
    pub(super) replace: bool,
    pub(super) visual: bool,
    pub(super) cursor_offset: usize,
    pub(super) cursor_style: VimCursorStyle,
    pub(super) indicator: &'static str,
    pub(super) showcmd: String,
    /// Keys held while an ambiguous mapping resolves (`jk`, `<Space>…`).
    pub(super) pending_prefix: String,
    /// Register currently recording a macro, for the status HUD.
    pub(super) macro_recording: Option<char>,
    /// Active `:`/`/`/`?` prompt line, ready to display as-is.
    pub(super) command_line: Option<String>,
    /// Byte offset of the editing cursor inside the command-line buffer.
    pub(super) command_line_cursor: Option<usize>,
    /// Engine options as of the last key, for `:set` ↔ editor sync.
    pub(super) options: VimOptions,
}

/// The subset of vimcore options the host mirrors into the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct VimOptions {
    pub(super) number: bool,
    pub(super) relativenumber: bool,
    pub(super) scrolloff: usize,
    pub(super) tabstop: usize,
    pub(super) shiftwidth: usize,
    pub(super) expandtab: bool,
    pub(super) hlsearch: bool,
    pub(super) incsearch: bool,
    pub(super) showmode: bool,
    pub(super) showcmd: bool,
}

impl VimOptions {
    fn from_options(options: &vimcore::options::Options) -> Self {
        Self {
            number: options.number,
            relativenumber: options.relativenumber,
            scrolloff: options.scrolloff,
            tabstop: options.tabstop.max(1),
            shiftwidth: options.shiftwidth.max(1),
            expandtab: options.expandtab,
            hlsearch: options.hlsearch,
            incsearch: options.incsearch,
            showmode: options.showmode,
            showcmd: options.showcmd,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VimCursorStyle {
    Block,
    Bar,
    Underline,
}

/// Visual selection kind without leaking vimcore types into the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VimVisualKind {
    Char,
    Line,
    Block,
}

/// Raw visual selection: anchor, engine cursor and kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct VimVisualState {
    pub(super) anchor: usize,
    pub(super) cursor: usize,
    pub(super) kind: VimVisualKind,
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
            let shifted = if keystroke.modifiers.shift
                && !keystroke.modifiers.control
                && !keystroke.modifiers.alt
                && !keystroke.modifiers.platform
            {
                keystroke.key.chars().next().map(shifted_char)
            } else {
                None
            };
            return match shifted {
                Some(c) => Some(Key {
                    modifiers: VimModifiers {
                        shift: false,
                        ..modifiers
                    },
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

/// Ctrl chords the host editor keeps in insert/replace mode. GUI muscle
/// memory wins over Vim for clipboard and undo/save; every other Ctrl chord
/// belongs to Vim (`<C-w>`, `<C-u>`, `<C-r>`, `<C-o>`, `<C-t>`, `<C-d>`,
/// `<C-a>`, `<C-p>`, `<C-v>`, `<C-k>`, `<C-[>` …). Platform (Cmd/Super) and
/// Alt chords always stay with the host.
const HOST_INSERT_CTRL_CHORDS: [&str; 5] = ["c", "v", "x", "z", "s"];

/// In insert/replace mode, modifier chords that stay with the host editor
/// (Ctrl-r redo, Ctrl-a select all, ...) instead of reaching vimcore.
/// `vim_owns_ctrl` false restores the old GUI-first behavior.
pub(super) fn insert_mode_chord_passthrough(
    insert: bool,
    keystroke: &Keystroke,
    vim_owns_ctrl: bool,
) -> bool {
    if !insert {
        return false;
    }
    if keystroke.modifiers.platform || keystroke.modifiers.alt {
        return true;
    }
    if !keystroke.modifiers.control {
        return false;
    }
    if !vim_owns_ctrl {
        return true;
    }
    let key = keystroke.key.to_ascii_lowercase();
    HOST_INSERT_CTRL_CHORDS.contains(&key.as_str())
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

/// Cheap content fingerprint: length plus a 64-bit hash. Used to notice
/// host-side text changes (and to validate Vim undo units) without cloning
/// the whole document.
pub(super) fn text_fingerprint(text: &str) -> (usize, u64) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    (text.len(), hasher.finish())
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

/// Class of a character for word-wise mouse selection (Vim's `iw` is
/// keyword/whitespace/punctuation based).
fn word_class(character: char) -> u8 {
    if character.is_whitespace() {
        0
    } else if character.is_alphanumeric() || character == '_' {
        1
    } else {
        2
    }
}

/// Inclusive-start, exclusive-end bounds of the word (or run of
/// whitespace/punctuation) around `offset`.
fn word_selection_bounds(text: &str, offset: usize) -> (usize, usize) {
    let offset = floor_char_boundary(text, offset);
    let Some(class) = text[offset..].chars().next().map(word_class) else {
        return (offset, offset);
    };
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, character)| word_class(*character) == class)
        .last()
        .map(|(index, _)| index)
        .unwrap_or(offset);
    let end = offset
        + text[offset..]
            .chars()
            .take_while(|character| word_class(*character) == class)
            .map(char::len_utf8)
            .sum::<usize>();
    (start, end)
}

/// Bounds of the line containing `offset`, without its newline.
fn line_selection_bounds(text: &str, offset: usize) -> (usize, usize) {
    let offset = floor_char_boundary(text, offset);
    let start = line_start_of(text, offset);
    let end = text[start..]
        .find('\n')
        .map(|index| start + index)
        .unwrap_or(text.len());
    (start, end)
}

/// Start byte of the character ending at `offset` (exclusive end → last char).
fn previous_char_start(text: &str, offset: usize) -> Option<usize> {
    let offset = floor_char_boundary(text, offset);
    if offset == 0 {
        return None;
    }
    let previous = text[..offset].chars().next_back()?;
    Some(offset - previous.len_utf8())
}

/// Default tab stop for Vim's virtual columns when the engine has no
/// `'tabstop'` yet. `:set tabstop` updates it through the summary.
/// Default tab stop for Vim's virtual columns when the engine has no
/// `'tabstop'` yet. `:set tabstop` updates it through the summary.
pub(super) const VIM_TAB_WIDTH: usize = 4;
/// Byte span of the character under the cursor (empty at EOL and on empty
/// lines), used to size the block cursor.
pub(super) fn cursor_span(text: &str, offset: usize) -> Range<usize> {
    let offset = floor_char_boundary(text, offset);
    match text[offset..].chars().next() {
        Some(character) if character != '\n' && character != '\r' => {
            offset..offset + character.len_utf8()
        }
        _ => offset..offset,
    }
}

fn char_display_width(character: char, column: usize, tab_width: usize) -> usize {
    match character {
        '\t' => tab_width.max(1) - (column % tab_width.max(1)),
        _ => character.width().unwrap_or(0),
    }
}

pub(super) fn virtual_column(text: &str, offset: usize, tab_width: usize) -> usize {
    let offset = floor_char_boundary(text, offset);
    let line_start = line_start_of(text, offset);
    let mut column = 0;
    for character in text[line_start..offset].chars() {
        column += char_display_width(character, column, tab_width);
    }
    column
}

fn offset_at_virtual_column(
    text: &str,
    line_start: usize,
    line_end: usize,
    target: usize,
    include_partial: bool,
    tab_width: usize,
) -> usize {
    let mut column = 0;
    for (index, character) in text[line_start..line_end].char_indices() {
        if column >= target {
            return line_start + index;
        }
        let width = char_display_width(character, column, tab_width);
        if column + width > target {
            return if include_partial {
                line_start + index + character.len_utf8()
            } else {
                line_start + index
            };
        }
        column += width;
    }
    line_end
}

pub(super) fn line_index_of(text: &str, offset: usize) -> usize {
    text[..floor_char_boundary(text, offset)]
        .matches('\n')
        .count()
}

/// Whether the block's caret should sit at the left edge of its line range
/// (the engine cursor is left of the anchor in virtual columns).
pub(super) fn block_cursor_reversed(
    text: &str,
    anchor: usize,
    cursor: usize,
    tab_width: usize,
) -> bool {
    virtual_column(text, cursor, tab_width) < virtual_column(text, anchor, tab_width)
}

/// Per-line byte ranges of a blockwise (`Ctrl-v`) selection, one range per
/// line between the anchor and cursor, inclusive. Columns are virtual
/// display columns so tabs and wide characters select a rectangle.
pub(super) fn block_visual_ranges(
    text: &str,
    anchor: usize,
    cursor: usize,
    tab_width: usize,
) -> Vec<Range<usize>> {
    let anchor = floor_char_boundary(text, anchor);
    let cursor = floor_char_boundary(text, cursor);
    let anchor_line = line_index_of(text, anchor);
    let cursor_line = line_index_of(text, cursor);
    let (first_line, last_line) = if anchor_line <= cursor_line {
        (anchor_line, cursor_line)
    } else {
        (cursor_line, anchor_line)
    };
    let anchor_column = virtual_column(text, anchor, tab_width);
    let cursor_column = virtual_column(text, cursor, tab_width);
    let (left, right) = if anchor_column <= cursor_column {
        (anchor_column, cursor_column)
    } else {
        (cursor_column, anchor_column)
    };
    let mut ranges = Vec::with_capacity(last_line.saturating_sub(first_line) + 1);
    let mut line_start = 0usize;
    for (line, part) in text.split('\n').enumerate() {
        let line_end = line_start + part.len();
        if line >= first_line && line <= last_line {
            let start =
                offset_at_virtual_column(text, line_start, line_end, left, false, tab_width);
            let end =
                offset_at_virtual_column(text, line_start, line_end, right + 1, true, tab_width)
                    .max(start);
            ranges.push(start..end);
        }
        if line >= last_line {
            break;
        }
        line_start = line_end + 1;
    }
    ranges
}

/// Cursor offsets for the replica rows of a block-insert session: each row's
/// insertion column (virtual) plus the text typed so far, clamped to the
/// row's content.
pub(super) fn block_insert_cursor_offsets(
    text: &str,
    rows: &[usize],
    anchor_column: usize,
    typed_width: usize,
    tab_width: usize,
) -> Vec<usize> {
    if rows.is_empty() {
        return Vec::new();
    }
    let target = anchor_column + typed_width;
    let max_row = rows.iter().copied().max().unwrap_or(0);
    let mut bounds = Vec::with_capacity(max_row + 1);
    let mut line_start = 0usize;
    for (line, part) in text.split('\n').enumerate() {
        let line_end = line_start + part.len();
        bounds.push((line_start, line_end));
        if line >= max_row {
            break;
        }
        line_start = line_end + 1;
    }
    rows.iter()
        .map(|&line| {
            let (line_start, line_end) = bounds
                .get(line)
                .copied()
                .unwrap_or((text.len(), text.len()));
            offset_at_virtual_column(text, line_start, line_end, target, false, tab_width)
        })
        .collect()
}

/// User Vim configuration, if present (`~/.vimcorerc`).
fn vimrc_text() -> Option<String> {
    let home = directories::UserDirs::new()?.home_dir().to_path_buf();
    std::fs::read_to_string(home.join(".vimcorerc")).ok()
}

/// Host side effects collected during one keypress, applied by the caller
/// once the engine call returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BufferJump {
    First,
    Last,
}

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
    pub(super) bell: bool,
    pub(super) buffer_cycle: Option<bool>,
    pub(super) buffer_jump: Option<BufferJump>,
    pub(super) search_changed: bool,
    pub(super) search_matches: Vec<Range<usize>>,
    pub(super) current_search: Option<Range<usize>>,
    /// Cursor before the first edit of an engine undo group.
    pub(super) undo_group_start: Option<usize>,
    /// Cursor after the last edit of an engine undo group.
    pub(super) undo_group_end: Option<usize>,
    /// `:action {id}` from a mapping; `strict` asks for misses to be reported.
    pub(super) host_action: Option<(String, bool)>,
    buffer_name: String,
    viewport: (usize, usize),
    columns: usize,
    undo_hints: Vec<usize>,
    redo_hints: Vec<usize>,
    history_fallback: usize,
}

impl VimHost for VimHostAdapter {
    fn viewport(&self) -> (usize, usize) {
        self.viewport
    }

    fn columns(&self) -> usize {
        if self.columns == 0 { 80 } else { self.columns }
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

    fn set_search_highlights(&mut self, matches: &[Range<usize>], current: Option<Range<usize>>) {
        self.search_changed = true;
        self.search_matches = matches.to_vec();
        self.current_search = current;
    }

    fn bell(&mut self) {
        self.bell = true;
    }

    fn cycle_buffer(&mut self, forward: bool) -> bool {
        self.buffer_cycle = Some(forward);
        true
    }

    fn first_buffer(&mut self) -> bool {
        self.buffer_jump = Some(BufferJump::First);
        true
    }

    fn last_buffer(&mut self) -> bool {
        self.buffer_jump = Some(BufferJump::Last);
        true
    }

    fn begin_undo_group(&mut self, _id: u64, cursor_offset: usize) {
        // The editor's native history stays authoritative: the host counts
        // the native entries each group produced so `u` can replay exactly
        // that many native undo steps (see `VimUndoState` in `vim_keys`).
        if self.undo_group_start.is_none() {
            self.undo_group_start = Some(cursor_offset);
        }
    }

    fn end_undo_group(&mut self, _id: u64, cursor_offset: usize) {
        self.undo_group_end = Some(cursor_offset);
    }

    fn dispatch_host_action_hinted(&mut self, id: &str, strict: bool) {
        self.host_action = Some((id.to_string(), strict));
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
        if self.undo_hints.is_empty() {
            Some(self.history_fallback)
        } else {
            Some(self.undo_hints.remove(0))
        }
    }

    fn redo(&mut self) -> Option<usize> {
        self.redo_requests += 1;
        if self.redo_hints.is_empty() {
            Some(self.history_fallback)
        } else {
            Some(self.redo_hints.remove(0))
        }
    }
}

/// Text mirror handed to the engine for one keypress. Borrowing the text
/// keeps the buffer and host borrows disjoint, which `Ctx` requires; edits
/// only clone when the key actually changes the buffer.
struct VimMirror<'a> {
    text: Cow<'a, str>,
}

impl<'a> VimMirror<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text: Cow::Borrowed(text),
        }
    }
}

impl VimBuffer for VimMirror<'_> {
    fn len(&self) -> usize {
        self.text.len()
    }

    fn line_count(&self) -> usize {
        let text = self.text.as_ref();
        if text.is_empty() {
            1
        } else if text.ends_with('\n') {
            text.split('\n').count() - 1
        } else {
            text.split('\n').count()
        }
    }

    fn char_at(&self, offset: usize) -> Option<char> {
        let text = self.text.as_ref();
        if offset > text.len() || !text.is_char_boundary(offset) {
            return None;
        }
        text[offset..].chars().next()
    }

    fn prev_char_offset(&self, offset: usize) -> Option<usize> {
        let text = self.text.as_ref();
        if offset == 0 || offset > text.len() || !text.is_char_boundary(offset) {
            return None;
        }
        text[..offset]
            .chars()
            .next_back()
            .map(|c| offset - c.len_utf8())
    }

    fn line_range(&self, line: usize) -> Range<usize> {
        let text = self.text.as_ref();
        let mut start = 0;
        for (index, part) in text.split('\n').enumerate() {
            if index == line {
                let end = if start + part.len() < text.len() {
                    start + part.len() + 1
                } else {
                    text.len()
                };
                return start..end;
            }
            start += part.len() + 1;
        }
        text.len()..text.len()
    }

    fn offset_to_line(&self, offset: usize) -> usize {
        let text = self.text.as_ref();
        let offset = floor_char_boundary(text, offset);
        text[..offset].split('\n').count() - 1
    }

    fn slice(&self, range: Range<usize>) -> String {
        self.text.get(range).unwrap_or("").to_string()
    }
}

impl VimBufferMut for VimMirror<'_> {
    fn insert_text(&mut self, offset: usize, text: &str) -> bool {
        if offset > self.text.len() || !self.text.is_char_boundary(offset) {
            return false;
        }
        self.text.to_mut().insert_str(offset, text);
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
        self.text.to_mut().replace_range(range, "");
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
        self.text.to_mut().replace_range(range, text);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Key, KeyKind, Keystroke, Mode, Modifiers, Position, ScrollAnchor, SharedGlobals, VimEngine,
        VimKeyOutcome, VisualKind, block_cursor_reversed, block_insert_cursor_offsets,
        block_visual_ranges, byte_offset_to_position, cursor_span, insert_mode_chord_passthrough,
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
        assert_eq!(
            visual_range_for(text, 12, 12, VisualKind::Char),
            Some(12..13)
        );
    }

    #[test]
    fn cursor_span_covers_the_character_under_the_cursor() {
        assert_eq!(cursor_span("abc", 0), 0..1);
        assert_eq!(cursor_span("aé", 1), 1..3);
        assert_eq!(cursor_span("a🎉", 1), 1..5);
        assert_eq!(cursor_span("a\nb", 1), 1..1);
        assert_eq!(cursor_span("", 0), 0..0);
        // Mid-character and out-of-range offsets floor to a boundary.
        assert_eq!(cursor_span("aé", 2), 1..3);
        assert_eq!(cursor_span("abc", 99), 3..3);
    }

    #[test]
    fn block_visual_ranges_form_a_rectangle() {
        assert_eq!(block_visual_ranges("abc\ndef", 0, 5, 4), vec![0..2, 4..6]);
        assert_eq!(block_visual_ranges("abc\ndef", 5, 0, 4), vec![0..2, 4..6]);
        assert!(block_cursor_reversed("abc\ndef", 5, 0, 4));
        assert!(!block_cursor_reversed("abc\ndef", 0, 5, 4));
        assert!(!block_cursor_reversed("abc\ndef", 5, 5, 4));

        // Tabs and wide characters use virtual display columns.
        let text = "abcd\n\tx\n日本";
        let anchor = 1;
        let cursor = 11; // 本, virtual column 2
        let ranges = block_visual_ranges(text, anchor, cursor, 4);
        assert_eq!(ranges.len(), 3);
        assert_eq!(ranges[0], 1..3);
        assert!(!block_cursor_reversed(text, anchor, cursor, 4));
        assert!(block_cursor_reversed(text, cursor, anchor, 4));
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
        assert_eq!(
            visual_range_for("one\n", 4, 4, VisualKind::Line),
            Some(3..4)
        );
        assert_eq!(visual_range_for("", 0, 0, VisualKind::Line), Some(0..0));
    }

    #[test]
    fn blockwise_visual_does_not_produce_a_linear_range() {
        assert_eq!(visual_range_for("one\ntwo", 0, 5, VisualKind::Block), None);
    }

    #[test]
    fn cursor_style_tracks_normal_insert_replace_and_visual_modes() {
        let mut s = Session::new("abc");
        assert_eq!(
            s.engine.summary().cursor_style,
            super::VimCursorStyle::Block
        );

        s.feed("i");
        assert_eq!(s.last().summary.cursor_style, super::VimCursorStyle::Bar);
        s.feed_key(Key::escape());
        assert_eq!(s.last().summary.cursor_style, super::VimCursorStyle::Block);

        s.feed("R");
        assert_eq!(
            s.last().summary.cursor_style,
            super::VimCursorStyle::Underline
        );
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
        assert_eq!(s.last().summary.indicator, "V-LINE");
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
    fn pending_mapping_settles_as_typed_on_timeout() {
        use vimcore::keymap::ModeClass;

        let mut engine = VimEngine::new(&SharedGlobals::default());
        engine
            .state
            .keymaps_mut()
            .map_str(ModeClass::Insert, "jk", "<Esc>");
        engine.sync_cursor("", 0);
        engine.handle_key("", Key::char('i'));
        let outcome = engine.handle_key("", Key::char('j'));
        assert!(engine.has_pending_prefix());
        assert_eq!(outcome.text, "");
        let outcome = engine.pending_timeout("");
        assert!(!engine.has_pending_prefix());
        assert_eq!(outcome.text, "j");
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
            let named_enter = matches!(&key.kind, KeyKind::Named(name) if name.as_str() == "enter");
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
    fn insert_mode_ctrl_chords_reach_the_engine() {
        // <C-w> deletes the word before the cursor, <C-u> to line start.
        let mut s = Session::new("");
        s.feed("iabc def");
        s.feed_key(Key::ctrl_char('w'));
        assert_eq!(s.text, "abc ");
        s.feed_key(Key::ctrl_char('u'));
        assert_eq!(s.text, "");

        // <C-t>/<C-d> shift the line while staying in insert.
        let mut s = Session::new("line");
        s.feed("i");
        s.feed_key(Key::ctrl_char('t'));
        assert_eq!(s.text, "    line");
        s.feed_key(Key::ctrl_char('d'));
        assert_eq!(s.text, "line");

        // <C-r> inserts a register.
        let mut s = Session::new("abc");
        s.feed("yiw");
        s.feed("i");
        s.feed_key(Key::ctrl_char('r'));
        s.feed("\"");
        assert_eq!(s.text, "abcabc");

        // <C-a> replays the last inserted text.
        let mut s = Session::new("");
        s.feed("ihey");
        s.feed_key(Key::escape());
        s.feed("A");
        s.feed_key(Key::ctrl_char('a'));
        assert_eq!(s.text, "heyhey");
    }

    #[test]
    fn command_line_summary_tracks_the_prompt_cursor() {
        let mut s = Session::new("abc");
        s.feed(":");
        s.feed("s/a");
        let summary = &s.last().summary;
        assert_eq!(summary.command_line.as_deref(), Some(":s/a"));
        assert_eq!(summary.command_line_cursor, Some(4));
        s.feed_key(Key::named("left"));
        let summary = &s.last().summary;
        assert_eq!(summary.command_line_cursor, Some(3));
    }

    #[test]
    fn mouse_word_and_line_selection_enter_visual_mode() {
        let mut engine = VimEngine::new(&SharedGlobals::default());
        engine.select_visual("foo bar baz", 5, false);
        let visual = engine.visual_state().expect("word selection");
        assert_eq!((visual.anchor, visual.cursor), (4, 6));
        assert_eq!(engine.visual_range("foo bar baz"), Some(4..7));

        engine.select_visual("foo bar baz", 5, true);
        let visual = engine.visual_state().expect("line selection");
        assert_eq!((visual.anchor, visual.cursor), (0, 10));
        assert_eq!(engine.visual_range("foo bar baz"), Some(0..11));
    }

    #[test]
    fn block_insert_offsets_follow_the_typed_width() {
        let text = "abc\ndef";
        assert_eq!(block_insert_cursor_offsets(text, &[0, 1], 1, 0, 4), [1, 5]);
        assert_eq!(block_insert_cursor_offsets(text, &[0, 1], 1, 2, 4), [3, 7]);
        // Short rows clamp to their content end.
        assert_eq!(
            block_insert_cursor_offsets("a\nlong", &[0, 1], 1, 2, 4),
            [1, 5]
        );
    }

    #[test]
    fn undo_groups_bracket_an_insert_session() {
        let mut s = Session::new("abc");
        // Entering insert moves the cursor only: no undo group yet.
        s.feed("i");
        assert_eq!(s.last().effects.undo_group_start, None);
        // The first edit opens the group...
        s.feed("x");
        assert!(s.last().effects.undo_group_start.is_some());
        assert_eq!(s.last().effects.undo_group_end, None);
        // ...more keys join it...
        s.feed("y");
        assert_eq!(s.last().effects.undo_group_start, None);
        assert_eq!(s.last().effects.undo_group_end, None);
        // ...and Escape closes it with the final cursor.
        s.feed_key(Key::escape());
        assert!(s.last().effects.undo_group_end.is_some());
    }

    #[test]
    fn ex_action_reaches_the_host_bridge() {
        let mut s = Session::new("abc");
        s.feed(":action FormatDocument");
        s.feed_key(Key::enter());
        assert_eq!(
            s.last()
                .effects
                .host_action
                .as_ref()
                .map(|(id, _)| id.as_str()),
            Some("FormatDocument")
        );
    }

    #[test]
    fn set_options_round_trip_through_the_summary() {
        let mut s = Session::new("abc");
        s.feed(":set number");
        s.feed_key(Key::enter());
        assert!(s.last().summary.options.number);
        s.feed(":set nonumber tabstop=8");
        s.feed_key(Key::enter());
        assert!(!s.last().summary.options.number);
        assert_eq!(s.last().summary.options.tabstop, 8);
    }

    #[test]
    fn gv_reselects_the_last_visual_range() {
        let mut s = Session::new("abcdef");
        s.feed("vll");
        assert!(s.last().summary.visual);
        s.feed_key(Key::escape());
        assert!(!s.last().summary.visual);
        s.feed("gv");
        assert!(s.last().summary.visual);
        assert_eq!(s.last().visual_range, Some(0..3));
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
    fn insert_mode_chord_policy_keeps_only_gui_ctrl_keys_on_the_host() {
        let chord = |key: &str| Keystroke {
            key: key.into(),
            modifiers: Modifiers {
                control: true,
                ..Default::default()
            },
            ..Keystroke::default()
        };
        // GUI clipboard/undo chords stay with the editor...
        for key in ["c", "v", "x", "z", "s"] {
            assert!(
                insert_mode_chord_passthrough(true, &chord(key), true),
                "{key}"
            );
        }
        // ...Vim gets everything else, and normal mode is untouched.
        for key in ["r", "w", "u", "o", "t", "d", "a", "p", "k", "[", "n"] {
            assert!(
                !insert_mode_chord_passthrough(true, &chord(key), true),
                "{key}"
            );
        }
        assert!(!insert_mode_chord_passthrough(false, &chord("r"), true));
        assert!(!insert_mode_chord_passthrough(true, &stroke("a"), true));
        // Users can restore GUI-first chord handling.
        assert!(insert_mode_chord_passthrough(true, &chord("r"), false));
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

        let mut s = Session::new("one two one two");
        s.feed("/two");
        s.feed_key(Key::enter());
        assert!(s.last().effects.search_changed);
        assert!(!s.last().effects.search_matches.is_empty());

        let mut s = Session::new("abc");
        s.feed(":bnext");
        s.feed_key(Key::enter());
        assert_eq!(s.last().effects.buffer_cycle, Some(true));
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
