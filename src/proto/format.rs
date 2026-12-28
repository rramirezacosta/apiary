//! Minimal, conservative `.proto` formatter: normalizes indentation without rewriting lines.

/// Reindents each line by brace depth, leaving line contents untouched.
pub fn format_source(source: &str, indent_size: usize) -> String {
    let indent = " ".repeat(indent_size);
    let mut out = String::with_capacity(source.len());
    let mut depth: i32 = 0;
    let mut in_block_comment = false;
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }
        let (opens, closes) = brace_delta(trimmed, &mut in_block_comment);
        let leading_closes = trimmed.chars().take_while(|&ch| ch == '}').count() as i32;
        let line_depth = (depth - leading_closes).max(0);
        for _ in 0..line_depth {
            out.push_str(&indent);
        }
        out.push_str(trimmed);
        out.push('\n');
        depth = (depth + opens - closes).max(0);
    }
    if !source.ends_with('\n') {
        out.pop();
    }
    out
}

/// Counts braces outside strings and comments on one line.
fn brace_delta(line: &str, in_block_comment: &mut bool) -> (i32, i32) {
    let mut opens = 0;
    let mut closes = 0;
    let mut in_string: Option<char> = None;
    let mut in_line_comment = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if *in_block_comment {
            if ch == '*' && chars.peek() == Some(&'/') {
                chars.next();
                *in_block_comment = false;
            }
            continue;
        }
        if in_line_comment {
            continue;
        }
        if let Some(quote) = in_string {
            if ch == '\\' {
                chars.next();
            } else if ch == quote {
                in_string = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_string = Some(ch),
            '/' if chars.peek() == Some(&'/') => {
                in_line_comment = true;
                chars.next();
            }
            '/' if chars.peek() == Some(&'*') => {
                *in_block_comment = true;
                chars.next();
            }
            '{' => opens += 1,
            '}' => closes += 1,
            _ => {}
        }
    }
    (opens, closes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reindents_blocks_and_keeps_comments() {
        let source = "syntax = \"proto3\";\nservice Greeter {\n// says hi\nrpc Say(Hello) returns (Hello);\n}\n";
        let formatted = format_source(source, 2);
        assert_eq!(
            formatted,
            "syntax = \"proto3\";\nservice Greeter {\n  // says hi\n  rpc Say(Hello) returns (Hello);\n}\n"
        );
    }

    #[test]
    fn ignores_braces_in_strings_and_comments() {
        let source = "option (x) = \"{\";\n// }\nmessage A {\n  string s = 1; // }\n}\n";
        let formatted = format_source(source, 2);
        assert_eq!(
            formatted,
            "option (x) = \"{\";\n// }\nmessage A {\n  string s = 1; // }\n}\n"
        );
    }

    #[test]
    fn preserves_single_line_blocks() {
        let source = "message A { string s = 1; }\nmessage B {\nmessage Inner { int32 a = 1; }\nint32 n = 1;\n}\n";
        assert_eq!(
            format_source(source, 2),
            "message A { string s = 1; }\nmessage B {\n  message Inner { int32 a = 1; }\n  int32 n = 1;\n}\n"
        );
    }
}
