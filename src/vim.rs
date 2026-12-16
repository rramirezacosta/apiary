//! Minimal Vim emulation: motions, operators, registers and text edits.
//! Pure string transformations with no GPUI dependency, unit-tested directly.


pub(crate) fn vim_append_position(text: &str, line: usize, column: usize) -> (usize, usize) {
    let lines = text.split('\n').collect::<Vec<_>>();
    let line = line.min(lines.len().saturating_sub(1));
    let line_len = lines.get(line).map(|line| line.chars().count()).unwrap_or(0);
    (line, (column + 1).min(line_len))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VimMotion {
    Left,
    Right,
    Down,
    Up,
    WordForward,
    WordEnd,
    WordBackward,
    WordEndBackward,
    LineStart,
    FirstNonBlank,
    LineEnd,
    FirstLine,
    LastLine,
    MatchBracket,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VimMotionKind {
    Exclusive,
    Inclusive,
    Linewise,
}

/// Result of applying a Vim operator/edit: new buffer text, what landed in
/// the unnamed register, and where the cursor should go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VimEdit {
    pub(crate) text: String,
    pub(crate) register: String,
    pub(crate) register_linewise: bool,
    pub(crate) line: usize,
    pub(crate) column: usize,
    pub(crate) enter_insert: bool,
}

pub(crate) fn vim_line_len(text: &str, line: usize) -> usize {
    text.split('\n')
        .nth(line)
        .map(|l| l.chars().count())
        .unwrap_or(0)
}

pub(crate) fn vim_clamp_position(text: &str, line: usize, column: usize) -> (usize, usize) {
    let line_count = text.split('\n').count();
    let line = line.min(line_count.saturating_sub(1));
    let column = column.min(vim_line_len(text, line).saturating_sub(1));
    (line, column)
}

pub(crate) fn vim_first_nonblank_column(line_text: &str) -> usize {
    line_text
        .chars()
        .position(|c| !c.is_whitespace())
        .unwrap_or(0)
}

pub(crate) fn vim_offset_of(text: &str, line: usize, column: usize) -> usize {
    let mut offset = 0;
    for (index, line_text) in text.split('\n').enumerate() {
        if index == line {
            return offset
                + line_text
                    .char_indices()
                    .nth(column)
                    .map(|(byte, _)| byte)
                    .unwrap_or(line_text.len());
        }
        offset += line_text.len() + 1;
    }
    text.len()
}

pub(crate) fn vim_position_of_offset(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let mut line_start = 0;
    for (index, line_text) in text.split('\n').enumerate() {
        let line_end = line_start + line_text.len();
        if offset <= line_end {
            return (index, text[line_start..offset].chars().count());
        }
        line_start = line_end + 1;
    }
    (text.split('\n').count().saturating_sub(1), 0)
}

pub(crate) fn vim_next_offset(text: &str, offset: usize) -> usize {
    text[offset.min(text.len())..]
        .chars()
        .next()
        .map(|c| offset + c.len_utf8())
        .unwrap_or(text.len())
}

/// End (exclusive) of an inclusive motion target on `line`: one char past
/// the target, never consuming the line's trailing newline.
pub(crate) fn vim_inclusive_end(text: &str, offset: usize, line: usize) -> usize {
    let line_end = vim_offset_of(text, line, vim_line_len(text, line));
    vim_next_offset(text, offset).min(line_end)
}

pub(crate) fn vim_char_class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

pub(crate) fn vim_word_forward(chars: &[char], mut index: usize) -> usize {
    let len = chars.len();
    if len == 0 || index >= len - 1 {
        return len.saturating_sub(1);
    }
    let start_class = vim_char_class(chars[index]);
    if start_class != 0 {
        while index < len && vim_char_class(chars[index]) == start_class {
            index += 1;
        }
    }
    while index < len && vim_char_class(chars[index]) == 0 {
        index += 1;
    }
    index.min(len - 1)
}

pub(crate) fn vim_word_end(chars: &[char], mut index: usize) -> usize {
    let len = chars.len();
    if len == 0 || index + 1 >= len {
        return len.saturating_sub(1);
    }
    index += 1;
    while index < len && vim_char_class(chars[index]) == 0 {
        index += 1;
    }
    if index >= len {
        return len - 1;
    }
    let class = vim_char_class(chars[index]);
    while index + 1 < len && vim_char_class(chars[index + 1]) == class {
        index += 1;
    }
    index
}

pub(crate) fn vim_word_backward(chars: &[char], mut index: usize) -> usize {
    if chars.is_empty() || index == 0 {
        return 0;
    }
    index -= 1;
    while index > 0 && vim_char_class(chars[index]) == 0 {
        index -= 1;
    }
    if vim_char_class(chars[index]) == 0 {
        return 0;
    }
    let class = vim_char_class(chars[index]);
    while index > 0 && vim_char_class(chars[index - 1]) == class {
        index -= 1;
    }
    index
}

pub(crate) fn vim_word_end_backward(chars: &[char], index: usize) -> usize {
    if chars.is_empty() || index == 0 {
        return 0;
    }
    // Land on the last char of the word ending at or before the cursor.
    let mut j = index - 1;
    while j > 0 && vim_char_class(chars[j]) == 0 {
        j -= 1;
    }
    if vim_char_class(chars[j]) == 0 {
        return 0;
    }
    // If the cursor is inside the same word (no whitespace skipped and the
    // previous char shares its class), the target is the previous word's
    // end: step to this word's start, then back over any whitespace.
    let in_same_word = j + 1 == index
        && vim_char_class(chars[index]) != 0
        && vim_char_class(chars[index]) == vim_char_class(chars[j]);
    if !in_same_word {
        return j;
    }
    let mut start = j;
    while start > 0 && vim_char_class(chars[start - 1]) == vim_char_class(chars[j]) {
        start -= 1;
    }
    if start == 0 {
        return 0;
    }
    let mut end = start - 1;
    while end > 0 && vim_char_class(chars[end]) == 0 {
        end -= 1;
    }
    end
}

pub(crate) fn vim_bracket_pair(c: char) -> Option<(char, char, bool)> {
    match c {
        '(' => Some(('(', ')', true)),
        '[' => Some(('[', ']', true)),
        '{' => Some(('{', '}', true)),
        ')' => Some(('(', ')', false)),
        ']' => Some(('[', ']', false)),
        '}' => Some(('{', '}', false)),
        _ => None,
    }
}

pub(crate) fn vim_match_bracket(chars: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    let (open, close, forward) = match chars.get(index).and_then(|c| vim_bracket_pair(*c)) {
        Some(pair) => pair,
        None => {
            // Find the first bracket on the rest of the cursor's line.
            let mut found = None;
            while index < chars.len() && chars[index] != '\n' {
                if vim_bracket_pair(chars[index]).is_some() {
                    found = Some(index);
                    break;
                }
                index += 1;
            }
            let index = found?;
            vim_bracket_pair(chars[index])?
        }
    };
    let mut depth = 0usize;
    if forward {
        let mut cursor = index;
        while cursor < chars.len() {
            if chars[cursor] == open {
                depth += 1;
            } else if chars[cursor] == close {
                depth -= 1;
                if depth == 0 {
                    return Some(cursor);
                }
            }
            cursor += 1;
        }
        None
    } else {
        let mut cursor = index + 1;
        while cursor > 0 {
            cursor -= 1;
            if chars[cursor] == close {
                depth += 1;
            } else if chars[cursor] == open {
                depth -= 1;
                if depth == 0 {
                    return Some(cursor);
                }
            }
        }
        None
    }
}

pub(crate) fn vim_motion_target(
    text: &str,
    line: usize,
    column: usize,
    motion: VimMotion,
    count: Option<usize>,
) -> Option<((usize, usize), VimMotionKind)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let last_line = lines.len().saturating_sub(1);
    let line = line.min(last_line);
    let line_len = lines[line].chars().count();
    let column = column.min(line_len.saturating_sub(1));
    let n = count.unwrap_or(1).max(1);
    let lines_len = |index: usize| lines[index].chars().count();
    let clamp_col = |index: usize, col: usize| col.min(lines_len(index).saturating_sub(1));

    let result = match motion {
        VimMotion::Left => ((line, column.saturating_sub(n)), VimMotionKind::Exclusive),
        VimMotion::Right => (
            (line, clamp_col(line, column + n)),
            VimMotionKind::Inclusive,
        ),
        VimMotion::Down => {
            let next = (line + n).min(last_line);
            ((next, clamp_col(next, column)), VimMotionKind::Linewise)
        }
        VimMotion::Up => {
            let next = line.saturating_sub(n);
            ((next, clamp_col(next, column)), VimMotionKind::Linewise)
        }
        VimMotion::LineStart => ((line, 0), VimMotionKind::Exclusive),
        VimMotion::FirstNonBlank => (
            (line, vim_first_nonblank_column(lines[line])),
            VimMotionKind::Exclusive,
        ),
        VimMotion::LineEnd => {
            let next = (line + n - 1).min(last_line);
            ((next, clamp_col(next, usize::MAX)), VimMotionKind::Inclusive)
        }
        VimMotion::FirstLine => {
            let next = count.map(|c| c.saturating_sub(1)).unwrap_or(0).min(last_line);
            (
                (next, vim_first_nonblank_column(lines[next])),
                VimMotionKind::Linewise,
            )
        }
        VimMotion::LastLine => {
            let next = count.map(|c| c.saturating_sub(1)).unwrap_or(last_line).min(last_line);
            (
                (next, vim_first_nonblank_column(lines[next])),
                VimMotionKind::Linewise,
            )
        }
        VimMotion::WordForward
        | VimMotion::WordEnd
        | VimMotion::WordBackward
        | VimMotion::WordEndBackward => {
            let chars: Vec<char> = text.chars().collect();
            if chars.is_empty() {
                return Some(((line, column), VimMotionKind::Exclusive));
            }
            let cursor_offset = vim_offset_of(text, line, column);
            let mut index = text[..cursor_offset].chars().count();
            for _ in 0..n {
                index = match motion {
                    VimMotion::WordForward => vim_word_forward(&chars, index),
                    VimMotion::WordEnd => vim_word_end(&chars, index),
                    VimMotion::WordBackward => vim_word_backward(&chars, index),
                    _ => vim_word_end_backward(&chars, index),
                };
            }
            let target_offset = text
                .char_indices()
                .nth(index)
                .map(|(byte, _)| byte)
                .unwrap_or(text.len());
            let (target_line, target_column) = vim_position_of_offset(text, target_offset);
            let position = vim_clamp_position(text, target_line, target_column);
            let kind = if motion == VimMotion::WordEnd {
                VimMotionKind::Inclusive
            } else {
                VimMotionKind::Exclusive
            };
            (position, kind)
        }
        VimMotion::MatchBracket => {
            let chars: Vec<char> = text.chars().collect();
            let cursor_offset = vim_offset_of(text, line, column);
            let start = text[..cursor_offset].chars().count();
            let matched = vim_match_bracket(&chars, start)?;
            let target_offset = text
                .char_indices()
                .nth(matched)
                .map(|(byte, _)| byte)
                .unwrap_or(text.len());
            (
                vim_position_of_offset(text, target_offset),
                VimMotionKind::Inclusive,
            )
        }
    };
    Some(result)
}

pub(crate) fn vim_apply_range(
    text: &str,
    start: usize,
    end: usize,
    op: char,
    orig_line: usize,
    orig_column: usize,
) -> VimEdit {
    let register = text[start..end].to_string();
    if op == 'y' {
        return VimEdit {
            text: text.to_string(),
            register,
            register_linewise: false,
            line: orig_line,
            column: orig_column,
            enter_insert: false,
        };
    }
    let new_text = format!("{}{}", &text[..start], &text[end..]);
    let (line, column) = vim_clamp_position(&new_text, {
        let (l, _) = vim_position_of_offset(&new_text, start);
        l
    }, vim_position_of_offset(&new_text, start).1);
    VimEdit {
        text: new_text,
        register,
        register_linewise: false,
        line,
        column,
        enter_insert: op == 'c',
    }
}

pub(crate) fn vim_apply_lines(
    text: &str,
    from: usize,
    to: usize,
    op: char,
    orig_line: usize,
    orig_column: usize,
) -> VimEdit {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let from = from.min(lines.len().saturating_sub(1));
    let to = to.min(lines.len().saturating_sub(1)).max(from);
    let register = lines[from..=to].join("\n");
    if op == 'y' {
        return VimEdit {
            text: text.to_string(),
            register,
            register_linewise: true,
            line: orig_line,
            column: orig_column,
            enter_insert: false,
        };
    }
    if op == 'c' {
        lines.splice(from..=to, [String::new()]);
        return VimEdit {
            text: lines.join("\n"),
            register,
            register_linewise: true,
            line: from,
            column: 0,
            enter_insert: true,
        };
    }
    lines.drain(from..=to);
    if lines.is_empty() {
        lines.push(String::new());
    }
    let line = from.min(lines.len() - 1);
    let column = vim_first_nonblank_column(&lines[line]);
    VimEdit {
        text: lines.join("\n"),
        register,
        register_linewise: true,
        line,
        column,
        enter_insert: false,
    }
}

pub(crate) fn vim_apply_operator(
    text: &str,
    line: usize,
    column: usize,
    op: char,
    motion: VimMotion,
    count: Option<usize>,
) -> Option<VimEdit> {
    let ((target_line, target_column), kind) = vim_motion_target(text, line, column, motion, count)?;
    if kind == VimMotionKind::Linewise {
        return Some(vim_apply_lines(
            text,
            line.min(target_line),
            line.max(target_line),
            op,
            line,
            column,
        ));
    }
    let cursor_offset = vim_offset_of(text, line, column);
    let target_offset = vim_offset_of(text, target_line, target_column);
    let (start, end) = if target_offset <= cursor_offset {
        let end = if kind == VimMotionKind::Inclusive {
            vim_inclusive_end(text, cursor_offset, line)
        } else {
            cursor_offset
        };
        (target_offset, end)
    } else {
        let end = if kind == VimMotionKind::Inclusive {
            vim_inclusive_end(text, target_offset, target_line)
        } else {
            target_offset
        };
        (cursor_offset, end)
    };
    if start == end && op != 'c' {
        // Nothing to delete/yank (e.g. d$ on an empty line): still a
        // well-defined no-op edit so the caller clears pending state.
        return Some(VimEdit {
            text: text.to_string(),
            register: String::new(),
            register_linewise: false,
            line,
            column,
            enter_insert: op == 'c',
        });
    }
    Some(vim_apply_range(text, start, end, op, line, column))
}

pub(crate) fn vim_delete_characters(
    text: &str,
    line: usize,
    column: usize,
    count: usize,
) -> Option<VimEdit> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let line = line.min(lines.len().saturating_sub(1));
    let current = &mut lines[line];
    let char_count = current.chars().count();
    if column >= char_count {
        return None;
    }
    let start = current.char_indices().nth(column).map(|(b, _)| b)?;
    let end_index = (column + count.max(1)).min(char_count);
    let end = current
        .char_indices()
        .nth(end_index)
        .map(|(b, _)| b)
        .unwrap_or(current.len());
    let register = current[start..end].to_string();
    current.replace_range(start..end, "");
    let new_column = column.min(current.chars().count().saturating_sub(1));
    Some(VimEdit {
        text: lines.join("\n"),
        register,
        register_linewise: false,
        line,
        column: new_column,
        enter_insert: false,
    })
}

pub(crate) fn vim_put(
    text: &str,
    line: usize,
    column: usize,
    register: &str,
    register_linewise: bool,
    after: bool,
    count: usize,
) -> Option<(String, usize, usize)> {
    let count = count.max(1);
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let line = line.min(lines.len().saturating_sub(1));
    if register_linewise {
        let register_lines: Vec<String> = register.split('\n').map(str::to_string).collect();
        let mut repeated: Vec<String> = Vec::with_capacity(register_lines.len() * count);
        for _ in 0..count {
            repeated.extend(register_lines.iter().cloned());
        }
        let insert_at = if after {
            (line + 1).min(lines.len())
        } else {
            line
        };
        let new_column = repeated
            .first()
            .map(|l| vim_first_nonblank_column(l))
            .unwrap_or(0);
        for (offset, put_line) in repeated.into_iter().enumerate() {
            lines.insert(insert_at + offset, put_line);
        }
        return Some((lines.join("\n"), insert_at, new_column));
    }
    if register.is_empty() {
        return None;
    }
    let inserted = register.repeat(count);
    let cursor_offset = vim_offset_of(text, line, column);
    let insert_at = if after {
        vim_inclusive_end(text, cursor_offset, line)
    } else {
        cursor_offset
    };
    let new_text = format!(
        "{}{}{}",
        &text[..insert_at],
        inserted,
        &text[insert_at..]
    );
    let (new_line, new_column) = vim_position_of_offset(&new_text, insert_at);
    let new_column = new_column.min(vim_line_len(&new_text, new_line).saturating_sub(1));
    Some((new_text, new_line, new_column))
}

pub(crate) fn vim_join_lines(text: &str, line: usize, count: usize) -> (String, usize, usize) {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let line = line.min(lines.len().saturating_sub(1));
    let joins = count.max(2) - 1;
    let mut join_column = vim_line_len(text, line);
    for _ in 0..joins {
        if line + 1 >= lines.len() {
            break;
        }
        let current = lines[line].trim_end().to_string();
        let next = lines[line + 1].trim_start().to_string();
        let joined = if current.is_empty() {
            next.clone()
        } else if next.is_empty() {
            current.clone()
        } else {
            format!("{current} {next}")
        };
        if current.is_empty() {
            join_column = 0;
        } else if !next.is_empty() {
            join_column = current.chars().count() + 1;
        } else {
            join_column = current.chars().count().saturating_sub(1);
        }
        lines[line] = joined;
        lines.remove(line + 1);
    }
    (lines.join("\n"), line, join_column)
}

pub(crate) fn vim_shift_lines(text: &str, line: usize, count: usize, indent: bool) -> String {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let start = line.min(lines.len().saturating_sub(1));
    let end = (start + count.max(1) - 1).min(lines.len() - 1);
    for index in start..=end {
        if indent {
            if !lines[index].is_empty() {
                lines[index] = format!("    {}", lines[index]);
            }
        } else {
            let spaces = lines[index].chars().take_while(|c| *c == ' ').count();
            let remove = spaces.min(4);
            if remove > 0 {
                lines[index] = lines[index].chars().skip(remove).collect();
            }
        }
    }
    lines.join("\n")
}

pub(crate) fn vim_replace_chars(
    text: &str,
    line: usize,
    column: usize,
    count: usize,
    replacement: char,
) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let line = line.min(lines.len().saturating_sub(1));
    let current = &mut lines[line];
    let char_count = current.chars().count();
    if column >= char_count {
        return None;
    }
    let start = current.char_indices().nth(column).map(|(b, _)| b)?;
    let end_index = (column + count.max(1)).min(char_count);
    let end = current
        .char_indices()
        .nth(end_index)
        .map(|(b, _)| b)
        .unwrap_or(current.len());
    let replacement_text: String = std::iter::repeat_n(replacement, end_index - column).collect();
    current.replace_range(start..end, &replacement_text);
    Some(lines.join("\n"))
}

pub(crate) fn vim_find_char(
    text: &str,
    line: usize,
    column: usize,
    target: char,
    forward: bool,
    before: bool,
) -> Option<usize> {
    let line_text = text.split('\n').nth(line)?;
    let chars: Vec<char> = line_text.chars().collect();
    if forward {
        let mut index = column + 1;
        while index < chars.len() {
            if chars[index] == target {
                return Some(if before {
                    if index == column + 1 {
                        column
                    } else {
                        index - 1
                    }
                } else {
                    index
                });
            }
            index += 1;
        }
        None
    } else {
        if column == 0 {
            return None;
        }
        let mut index = column;
        while index > 0 {
            index -= 1;
            if chars[index] == target {
                return Some(if before {
                    if index + 1 == column {
                        column
                    } else {
                        index + 1
                    }
                } else {
                    index
                });
            }
        }
        None
    }
}

pub(crate) fn vim_motion_for_char(command: char) -> Option<VimMotion> {
    match command {
        'h' => Some(VimMotion::Left),
        'l' => Some(VimMotion::Right),
        'j' => Some(VimMotion::Down),
        'k' => Some(VimMotion::Up),
        'w' => Some(VimMotion::WordForward),
        'e' => Some(VimMotion::WordEnd),
        'b' => Some(VimMotion::WordBackward),
        '0' => Some(VimMotion::LineStart),
        '^' => Some(VimMotion::FirstNonBlank),
        '$' => Some(VimMotion::LineEnd),
        'G' => Some(VimMotion::LastLine),
        '%' => Some(VimMotion::MatchBracket),
        _ => None,
    }
}

pub(crate) fn vim_shifted_char(c: char) -> char {
    match c {
        'a'..='z' => c.to_ascii_uppercase(),
        '4' => '$',
        '5' => '%',
        '6' => '^',
        '.' => '>',
        ',' => '<',
        _ => c,
    }
}
