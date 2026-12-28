//! GraphQL lexer, AST and SDL parser.
//!
//! Supports the type system definition language (SDL) and skips executable
//! definitions (`query`, `mutation`, `subscription`, `fragment`, `{ … }`)
//! while recording them for later use.

// The AST mirrors the GraphQL spec; a few nodes are only consumed by the
// request-execution and completion layers.
#![allow(dead_code)]

use std::fmt;

/// Zero-based source position (line, column), matching LSP positions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: usize,
    pub column: usize,
}

impl Pos {
    pub fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

#[derive(Clone, Debug)]
pub struct ParseError {
    pub message: String,
    pub pos: Pos,
    pub end: Pos,
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} (line {}, column {})",
            self.message,
            self.pos.line + 1,
            self.pos.column + 1
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeRef {
    Named(String),
    List(Box<TypeRef>),
    NonNull(Box<TypeRef>),
}

impl TypeRef {
    pub fn named_type(&self) -> &str {
        match self {
            Self::Named(name) => name,
            Self::List(inner) | Self::NonNull(inner) => inner.named_type(),
        }
    }

    pub fn is_non_null(&self) -> bool {
        matches!(self, Self::NonNull(_))
    }
}

impl fmt::Display for TypeRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => formatter.write_str(name),
            Self::List(inner) => write!(formatter, "[{inner}]"),
            Self::NonNull(inner) => write!(formatter, "{inner}!"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SchemaDoc {
    pub schema: Option<SchemaDef>,
    pub types: Vec<TypeDef>,
    pub directives: Vec<DirectiveDef>,
    pub operations: Vec<ExecutableOperation>,
    pub fragments: Vec<FragmentDef>,
    pub comments: Vec<Comment>,
}

/// A `query`, `mutation` or `subscription` with its selections.
#[derive(Clone, Debug)]
pub struct ExecutableOperation {
    pub kind: String,
    pub name: Option<String>,
    pub variables: Vec<VariableDef>,
    pub selections: Vec<Selection>,
    pub pos: Pos,
    pub end: Pos,
}

#[derive(Clone, Debug)]
pub struct VariableDef {
    pub name: String,
    pub ty: TypeRef,
    pub default: Option<String>,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct FragmentDef {
    pub name: String,
    pub type_condition: String,
    pub selections: Vec<Selection>,
    pub pos: Pos,
    pub end: Pos,
}

#[derive(Clone, Debug)]
pub enum Selection {
    Field(FieldSelection),
    FragmentSpread {
        name: String,
        pos: Pos,
    },
    InlineFragment {
        type_condition: Option<String>,
        selections: Vec<Selection>,
        pos: Pos,
    },
}

#[derive(Clone, Debug)]
pub struct FieldSelection {
    pub alias: Option<String>,
    pub name: String,
    pub args: Vec<(String, String)>,
    pub directives: Vec<DirectiveUse>,
    pub selections: Vec<Selection>,
    pub pos: Pos,
    pub end: Pos,
}

impl Selection {
    pub fn pos(&self) -> Pos {
        match self {
            Self::Field(field) => field.pos,
            Self::FragmentSpread { pos, .. } | Self::InlineFragment { pos, .. } => *pos,
        }
    }
}

impl ExecutableOperation {
    /// Renders the operation back as GraphQL source, used to seed request tabs.
    pub fn to_query(&self) -> String {
        let mut output = self.kind.clone();
        if let Some(name) = &self.name {
            output.push(' ');
            output.push_str(name);
        }
        if !self.variables.is_empty() {
            output.push('(');
            output.push_str(
                &self
                    .variables
                    .iter()
                    .map(|variable| {
                        let mut rendered = format!("${}: {}", variable.name, variable.ty);
                        if let Some(default) = &variable.default {
                            rendered.push_str(&format!(" = {default}"));
                        }
                        rendered
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            output.push(')');
        }
        output.push(' ');
        write_selections(&self.selections, 1, &mut output);
        output
    }
}

fn write_selections(selections: &[Selection], indent: usize, output: &mut String) {
    let pad = "  ".repeat(indent);
    output.push('{');
    for selection in selections {
        output.push('\n');
        output.push_str(&pad);
        match selection {
            Selection::Field(field) => {
                if let Some(alias) = &field.alias {
                    output.push_str(alias);
                    output.push_str(": ");
                }
                output.push_str(&field.name);
                if !field.args.is_empty() {
                    output.push('(');
                    output.push_str(
                        &field
                            .args
                            .iter()
                            .map(|(name, value)| format!("{name}: {value}"))
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                    output.push(')');
                }
                for directive in &field.directives {
                    output.push_str(&format!(" @{}", directive.name));
                    if !directive.args.is_empty() {
                        output.push('(');
                        output.push_str(
                            &directive
                                .args
                                .iter()
                                .map(|(name, value)| format!("{name}: {value}"))
                                .collect::<Vec<_>>()
                                .join(", "),
                        );
                        output.push(')');
                    }
                }
                if !field.selections.is_empty() {
                    output.push(' ');
                    write_selections(&field.selections, indent + 1, output);
                }
            }
            Selection::FragmentSpread { name, .. } => {
                output.push_str(&format!("...{name}"));
            }
            Selection::InlineFragment {
                type_condition,
                selections,
                ..
            } => {
                output.push_str("...");
                if let Some(condition) = type_condition {
                    output.push_str(&format!(" on {condition} "));
                } else {
                    output.push(' ');
                }
                write_selections(selections, indent + 1, output);
            }
        }
    }
    output.push('\n');
    output.push_str(&"  ".repeat(indent.saturating_sub(1)));
    output.push('}');
}

#[derive(Clone, Debug, Default)]
pub struct SchemaDef {
    pub query: Option<String>,
    pub mutation: Option<String>,
    pub subscription: Option<String>,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct TypeDef {
    pub name: String,
    pub description: Option<String>,
    pub kind: TypeKind,
    pub directives: Vec<DirectiveUse>,
    pub pos: Pos,
    pub end: Pos,
    pub extend: bool,
}

#[derive(Clone, Debug)]
pub enum TypeKind {
    Scalar,
    Object {
        interfaces: Vec<String>,
        fields: Vec<FieldDef>,
    },
    Interface {
        interfaces: Vec<String>,
        fields: Vec<FieldDef>,
    },
    Union {
        members: Vec<String>,
    },
    Enum {
        values: Vec<EnumValueDef>,
    },
    InputObject {
        fields: Vec<InputValueDef>,
    },
}

impl TypeKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            Self::Object { .. } => "type",
            Self::Interface { .. } => "interface",
            Self::Union { .. } => "union",
            Self::Enum { .. } => "enum",
            Self::InputObject { .. } => "input",
        }
    }
}

#[derive(Clone, Debug)]
pub struct FieldDef {
    pub name: String,
    pub description: Option<String>,
    pub args: Vec<InputValueDef>,
    pub ty: TypeRef,
    pub directives: Vec<DirectiveUse>,
    pub pos: Pos,
    pub end: Pos,
}

#[derive(Clone, Debug)]
pub struct InputValueDef {
    pub name: String,
    pub description: Option<String>,
    pub ty: TypeRef,
    pub default: Option<String>,
    pub directives: Vec<DirectiveUse>,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct EnumValueDef {
    pub name: String,
    pub description: Option<String>,
    pub directives: Vec<DirectiveUse>,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct DirectiveDef {
    pub name: String,
    pub description: Option<String>,
    pub args: Vec<InputValueDef>,
    pub repeatable: bool,
    pub locations: Vec<String>,
    pub pos: Pos,
    pub end: Pos,
}

#[derive(Clone, Debug)]
pub struct DirectiveUse {
    pub name: String,
    pub args: Vec<(String, String)>,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct Comment {
    pub text: String,
    pub pos: Pos,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TokenKind {
    Name,
    Int,
    Float,
    Str,
    Punct(char),
    Spread,
    Eof,
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    text: String,
    raw: String,
    pos: Pos,
    end: Pos,
}

struct Lexer {
    chars: Vec<char>,
    index: usize,
    line: usize,
    column: usize,
    comments: Vec<Comment>,
}

impl Lexer {
    fn new(source: &str) -> Self {
        Self {
            chars: source.chars().collect(),
            index: 0,
            line: 0,
            column: 0,
            comments: Vec::new(),
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.index).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.index + offset).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.index += 1;
        if ch == '\n' {
            self.line += 1;
            self.column = 0;
        } else if ch == '\r' {
            if self.peek() != Some('\n') {
                self.line += 1;
                self.column = 0;
            }
        } else {
            self.column += 1;
        }
        Some(ch)
    }

    fn pos(&self) -> Pos {
        Pos::new(self.line, self.column)
    }

    fn skip_ignored(&mut self) {
        loop {
            match self.peek() {
                Some(' ' | '\t' | ',' | '\u{feff}') => {
                    self.bump();
                }
                Some('\n' | '\r') => {
                    self.bump();
                }
                Some('#') => {
                    let pos = self.pos();
                    let mut text = String::new();
                    while let Some(ch) = self.peek() {
                        if ch == '\n' || ch == '\r' {
                            break;
                        }
                        text.push(ch);
                        self.bump();
                    }
                    self.comments.push(Comment { text, pos });
                }
                _ => break,
            }
        }
    }

    fn next_token(&mut self) -> Token {
        self.skip_ignored();
        let pos = self.pos();
        let Some(ch) = self.peek() else {
            return Token {
                kind: TokenKind::Eof,
                text: String::new(),
                raw: String::new(),
                pos,
                end: pos,
            };
        };
        if ch == '.' && self.peek_at(1) == Some('.') && self.peek_at(2) == Some('.') {
            self.bump();
            self.bump();
            self.bump();
            return Token {
                kind: TokenKind::Spread,
                text: "...".to_string(),
                raw: "...".to_string(),
                pos,
                end: self.pos(),
            };
        }
        if matches!(
            ch,
            '!' | '$' | '&' | '(' | ')' | ':' | '=' | '@' | '[' | ']' | '{' | '|' | '}'
        ) {
            self.bump();
            return Token {
                kind: TokenKind::Punct(ch),
                text: ch.to_string(),
                raw: ch.to_string(),
                pos,
                end: self.pos(),
            };
        }
        if ch == '"' {
            return self.read_string(pos);
        }
        if ch == '-' || ch.is_ascii_digit() {
            return self.read_number(pos);
        }
        if ch == '_' || ch.is_ascii_alphabetic() {
            let mut text = String::new();
            while let Some(ch) = self.peek() {
                if ch == '_' || ch.is_ascii_alphanumeric() {
                    text.push(ch);
                    self.bump();
                } else {
                    break;
                }
            }
            return Token {
                kind: TokenKind::Name,
                raw: text.clone(),
                text,
                pos,
                end: self.pos(),
            };
        }
        self.bump();
        Token {
            kind: TokenKind::Punct(ch),
            text: ch.to_string(),
            raw: ch.to_string(),
            pos,
            end: self.pos(),
        }
    }

    fn read_number(&mut self, pos: Pos) -> Token {
        let mut raw = String::new();
        let mut is_float = false;
        if self.peek() == Some('-') {
            raw.push('-');
            self.bump();
        }
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() {
                raw.push(ch);
                self.bump();
            } else {
                break;
            }
        }
        if self.peek() == Some('.') {
            is_float = true;
            raw.push('.');
            self.bump();
            while let Some(ch) = self.peek() {
                if ch.is_ascii_digit() {
                    raw.push(ch);
                    self.bump();
                } else {
                    break;
                }
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            is_float = true;
            raw.push(self.bump().unwrap_or('e'));
            if matches!(self.peek(), Some('+' | '-')) {
                raw.push(self.bump().unwrap_or('+'));
            }
            while let Some(ch) = self.peek() {
                if ch.is_ascii_digit() {
                    raw.push(ch);
                    self.bump();
                } else {
                    break;
                }
            }
        }
        Token {
            kind: if is_float {
                TokenKind::Float
            } else {
                TokenKind::Int
            },
            text: raw.clone(),
            raw,
            pos,
            end: self.pos(),
        }
    }

    fn read_string(&mut self, pos: Pos) -> Token {
        let block = self.peek_at(1) == Some('"') && self.peek_at(2) == Some('"');
        let mut raw = String::new();
        if block {
            raw.push_str("\"\"\"");
            self.bump();
            self.bump();
            self.bump();
            let mut text = String::new();
            loop {
                match self.peek() {
                    None => break,
                    Some('"') if self.peek_at(1) == Some('"') && self.peek_at(2) == Some('"') => {
                        raw.push_str("\"\"\"");
                        self.bump();
                        self.bump();
                        self.bump();
                        break;
                    }
                    Some('\\')
                        if self.peek_at(1) == Some('"')
                            && self.peek_at(2) == Some('"')
                            && self.peek_at(3) == Some('"') =>
                    {
                        raw.push_str("\\\"\"\"");
                        self.bump();
                        self.bump();
                        self.bump();
                        self.bump();
                        text.push_str("\"\"\"");
                    }
                    Some(ch) => {
                        raw.push(ch);
                        text.push(ch);
                        self.bump();
                    }
                }
            }
            return Token {
                kind: TokenKind::Str,
                text: dedent_block_string(&text),
                raw,
                pos,
                end: self.pos(),
            };
        }
        raw.push('"');
        self.bump();
        let mut text = String::new();
        loop {
            match self.peek() {
                None | Some('\n' | '\r') => break,
                Some('"') => {
                    raw.push('"');
                    self.bump();
                    break;
                }
                Some('\\') => {
                    raw.push('\\');
                    self.bump();
                    match self.peek() {
                        Some(escaped) => {
                            raw.push(escaped);
                            self.bump();
                            match escaped {
                                '"' => text.push('"'),
                                '\\' => text.push('\\'),
                                '/' => text.push('/'),
                                'b' => text.push('\u{0008}'),
                                'f' => text.push('\u{000c}'),
                                'n' => text.push('\n'),
                                'r' => text.push('\r'),
                                't' => text.push('\t'),
                                'u' => {
                                    let mut digits = String::new();
                                    for _ in 0..4 {
                                        if let Some(digit) = self.peek() {
                                            if digit.is_ascii_hexdigit() {
                                                digits.push(digit);
                                                raw.push(digit);
                                                self.bump();
                                            } else {
                                                break;
                                            }
                                        }
                                    }
                                    if let Ok(code) = u32::from_str_radix(&digits, 16)
                                        && let Some(decoded) = char::from_u32(code)
                                    {
                                        text.push(decoded);
                                    }
                                }
                                other => text.push(other),
                            }
                        }
                        None => break,
                    }
                }
                Some(ch) => {
                    raw.push(ch);
                    text.push(ch);
                    self.bump();
                }
            }
        }
        Token {
            kind: TokenKind::Str,
            text,
            raw,
            pos,
            end: self.pos(),
        }
    }
}

/// Implements the block-string indentation algorithm from the GraphQL spec.
fn dedent_block_string(raw: &str) -> String {
    let lines: Vec<&str> = raw.split('\n').collect();
    // GraphQL spec §2.9.4 defines block-string indentation as ASCII space/tab only.
    let leading_indent = |line: &str| {
        line.bytes()
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count()
    };
    let common_indent = lines
        .iter()
        .skip(1)
        .filter(|line| {
            !line
                .trim_matches(|ch: char| matches!(ch, ' ' | '\t' | '\r'))
                .is_empty()
        })
        .map(|line| leading_indent(line))
        .min()
        .unwrap_or(0);
    let mut output = String::new();
    for (index, line) in lines.iter().enumerate() {
        let line = if index == 0 {
            line.trim_end()
        } else if line
            .trim_matches(|ch: char| matches!(ch, ' ' | '\t' | '\r'))
            .is_empty()
        {
            ""
        } else {
            let strip = common_indent.min(leading_indent(line));
            &line[strip..]
        };
        if index > 0 {
            output.push('\n');
        }
        output.push_str(line.trim_end_matches('\r'));
    }
    output.trim().to_string()
}

const MAX_PARSE_DEPTH: usize = 64;

pub struct Parser {
    tokens: Vec<Token>,
    index: usize,
    prev_end: Pos,
    comments: Vec<Comment>,
    depth: usize,
}

impl Parser {
    pub fn new(source: &str) -> Self {
        let mut lexer = Lexer::new(source);
        let mut tokens = Vec::new();
        loop {
            let token = lexer.next_token();
            let done = token.kind == TokenKind::Eof;
            tokens.push(token);
            if done {
                break;
            }
        }
        Self {
            tokens,
            index: 0,
            prev_end: Pos::default(),
            comments: lexer.comments,
            depth: 0,
        }
    }

    fn push_depth(&mut self) -> Result<(), ParseError> {
        if self.depth >= MAX_PARSE_DEPTH {
            return Err(self.error("Maximum GraphQL nesting depth exceeded".to_string()));
        }
        self.depth += 1;
        Ok(())
    }

    fn pop_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.index.min(self.tokens.len() - 1)]
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    fn at_eof(&self) -> bool {
        self.peek_kind() == &TokenKind::Eof
    }

    fn bump(&mut self) -> Token {
        let token = self.peek().clone();
        self.prev_end = token.end;
        if self.index < self.tokens.len() - 1 {
            self.index += 1;
        }
        token
    }

    fn check_punct(&self, punct: char) -> bool {
        matches!(self.peek_kind(), TokenKind::Punct(ch) if *ch == punct)
    }

    fn eat_punct(&mut self, punct: char) -> bool {
        if self.check_punct(punct) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect_punct(&mut self, punct: char) -> Result<(), ParseError> {
        if self.eat_punct(punct) {
            Ok(())
        } else {
            Err(self.error(format!("Expected `{punct}`")))
        }
    }

    fn check_name(&self, name: &str) -> bool {
        matches!(self.peek_kind(), TokenKind::Name) && self.peek().text == name
    }

    fn eat_name(&mut self, name: &str) -> bool {
        if self.check_name(name) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect_name(&mut self) -> Result<String, ParseError> {
        if matches!(self.peek_kind(), TokenKind::Name) {
            Ok(self.bump().text)
        } else {
            Err(self.error("Expected a name".to_string()))
        }
    }

    fn error(&self, message: String) -> ParseError {
        let token = self.peek();
        ParseError {
            message,
            pos: token.pos,
            end: token.end,
        }
    }

    fn take_description(&mut self) -> Option<String> {
        if matches!(self.peek_kind(), TokenKind::Str) {
            Some(self.bump().text)
        } else {
            None
        }
    }

    fn parse_type_ref(&mut self) -> Result<TypeRef, ParseError> {
        self.push_depth()?;
        let result = (|| {
            let base = if self.eat_punct('[') {
                let inner = self.parse_type_ref()?;
                self.expect_punct(']')?;
                TypeRef::List(Box::new(inner))
            } else {
                TypeRef::Named(self.expect_name()?)
            };
            if self.eat_punct('!') {
                Ok(TypeRef::NonNull(Box::new(base)))
            } else {
                Ok(base)
            }
        })();
        self.pop_depth();
        result
    }

    fn parse_directives(&mut self) -> Result<Vec<DirectiveUse>, ParseError> {
        let mut directives = Vec::new();
        while self.check_punct('@') {
            let pos = self.peek().pos;
            self.bump();
            let name = self.expect_name()?;
            let mut args = Vec::new();
            if self.eat_punct('(') {
                while !self.check_punct(')') {
                    let arg_name = self.expect_name()?;
                    self.expect_punct(':')?;
                    let value = self.parse_value()?;
                    args.push((arg_name, value));
                }
                self.expect_punct(')')?;
            }
            directives.push(DirectiveUse { name, args, pos });
        }
        Ok(directives)
    }

    /// Parses a GraphQL value literal and renders it back as source text.
    fn parse_value(&mut self) -> Result<String, ParseError> {
        self.push_depth()?;
        let result = match self.peek_kind().clone() {
            TokenKind::Int | TokenKind::Float | TokenKind::Name => Ok(self.bump().text),
            TokenKind::Str => {
                let token = self.bump();
                Ok(serde_json::to_string(&token.text).unwrap_or(token.raw))
            }
            TokenKind::Punct('$') => {
                self.bump();
                self.expect_name().map(|name| format!("${name}"))
            }
            TokenKind::Punct('[') => {
                self.bump();
                let mut items = Vec::new();
                while !self.check_punct(']') {
                    match self.parse_value() {
                        Ok(item) => items.push(item),
                        Err(error) => {
                            self.pop_depth();
                            return Err(error);
                        }
                    }
                }
                self.expect_punct(']')
                    .map(|()| format!("[{}]", items.join(", ")))
            }
            TokenKind::Punct('{') => {
                self.bump();
                let mut entries = Vec::new();
                while !self.check_punct('}') {
                    let name = match self.expect_name() {
                        Ok(name) => name,
                        Err(error) => {
                            self.pop_depth();
                            return Err(error);
                        }
                    };
                    if let Err(error) = self.expect_punct(':') {
                        self.pop_depth();
                        return Err(error);
                    }
                    let value = match self.parse_value() {
                        Ok(value) => value,
                        Err(error) => {
                            self.pop_depth();
                            return Err(error);
                        }
                    };
                    entries.push(format!("{name}: {value}"));
                }
                self.expect_punct('}')
                    .map(|()| format!("{{ {} }}", entries.join(", ")))
            }
            _ => Err(self.error("Expected a value".to_string())),
        };
        self.pop_depth();
        result
    }

    fn parse_input_value_def(&mut self) -> Result<InputValueDef, ParseError> {
        let description = self.take_description();
        let pos = self.peek().pos;
        let name = self.expect_name()?;
        self.expect_punct(':')?;
        let ty = self.parse_type_ref()?;
        let default = if self.eat_punct('=') {
            Some(self.parse_value()?)
        } else {
            None
        };
        let directives = self.parse_directives()?;
        Ok(InputValueDef {
            name,
            description,
            ty,
            default,
            directives,
            pos,
        })
    }

    fn parse_argument_defs(&mut self) -> Result<Vec<InputValueDef>, ParseError> {
        let mut args = Vec::new();
        if self.eat_punct('(') {
            while !self.check_punct(')') {
                args.push(self.parse_input_value_def()?);
            }
            self.expect_punct(')')?;
        }
        Ok(args)
    }

    fn parse_field_defs(&mut self) -> Result<Vec<FieldDef>, ParseError> {
        self.expect_punct('{')?;
        let mut fields = Vec::new();
        while !self.check_punct('}') {
            if self.at_eof() {
                return Err(self.error("Unterminated field list".to_string()));
            }
            let description = self.take_description();
            let pos = self.peek().pos;
            let name = self.expect_name()?;
            let args = self.parse_argument_defs()?;
            self.expect_punct(':')?;
            let ty = self.parse_type_ref()?;
            let directives = self.parse_directives()?;
            fields.push(FieldDef {
                name,
                description,
                args,
                ty,
                directives,
                pos,
                end: self.prev_end,
            });
        }
        self.expect_punct('}')?;
        Ok(fields)
    }

    fn parse_interfaces(&mut self) -> Result<Vec<String>, ParseError> {
        let mut interfaces = Vec::new();
        if self.eat_name("implements") {
            loop {
                interfaces.push(self.expect_name()?);
                if !self.eat_punct('&') {
                    break;
                }
            }
        }
        Ok(interfaces)
    }

    fn parse_enum_values(&mut self) -> Result<Vec<EnumValueDef>, ParseError> {
        self.expect_punct('{')?;
        let mut values = Vec::new();
        while !self.check_punct('}') {
            let description = self.take_description();
            let pos = self.peek().pos;
            let name = self.expect_name()?;
            let directives = self.parse_directives()?;
            values.push(EnumValueDef {
                name,
                description,
                directives,
                pos,
            });
        }
        self.expect_punct('}')?;
        Ok(values)
    }

    fn parse_union_members(&mut self) -> Result<Vec<String>, ParseError> {
        let mut members = Vec::new();
        self.expect_punct('=')?;
        self.eat_punct('|');
        loop {
            members.push(self.expect_name()?);
            if !self.eat_punct('|') {
                break;
            }
        }
        Ok(members)
    }

    fn parse_schema_def(&mut self) -> Result<SchemaDef, ParseError> {
        let pos = self.peek().pos;
        let _directives = self.parse_directives()?;
        self.expect_punct('{')?;
        let mut definition = SchemaDef {
            pos,
            ..Default::default()
        };
        while !self.check_punct('}') {
            let operation = self.expect_name()?;
            self.expect_punct(':')?;
            let name = self.expect_name()?;
            match operation.as_str() {
                "query" => definition.query = Some(name),
                "mutation" => definition.mutation = Some(name),
                "subscription" => definition.subscription = Some(name),
                _ => {
                    return Err(self.error(format!(
                        "Unknown schema operation `{operation}` (expected query, mutation or subscription)"
                    )));
                }
            }
        }
        self.expect_punct('}')?;
        Ok(definition)
    }

    fn parse_directive_def(&mut self) -> Result<DirectiveDef, ParseError> {
        let pos = self.peek().pos;
        self.expect_punct('@')?;
        let name = self.expect_name()?;
        let args = self.parse_argument_defs()?;
        let repeatable = self.eat_name("repeatable");
        self.expect_name_is("on")?;
        self.eat_punct('|');
        let mut locations = Vec::new();
        loop {
            locations.push(self.expect_name()?);
            if !self.eat_punct('|') {
                break;
            }
        }
        Ok(DirectiveDef {
            name,
            description: None,
            args,
            repeatable,
            locations,
            pos,
            end: self.prev_end,
        })
    }

    fn expect_name_is(&mut self, expected: &str) -> Result<(), ParseError> {
        if self.eat_name(expected) {
            Ok(())
        } else {
            Err(self.error(format!("Expected `{expected}`")))
        }
    }

    fn parse_type_definition(&mut self, extend: bool) -> Result<TypeDef, ParseError> {
        let pos = self.peek().pos;
        let keyword = self.expect_name()?;
        let name = self.expect_name()?;
        let (kind, directives) = match keyword.as_str() {
            "scalar" => (TypeKind::Scalar, self.parse_directives()?),
            "type" => {
                let interfaces = self.parse_interfaces()?;
                let directives = self.parse_directives()?;
                let fields = if self.check_punct('{') {
                    self.parse_field_defs()?
                } else {
                    Vec::new()
                };
                (TypeKind::Object { interfaces, fields }, directives)
            }
            "interface" => {
                let interfaces = self.parse_interfaces()?;
                let directives = self.parse_directives()?;
                let fields = if self.check_punct('{') {
                    self.parse_field_defs()?
                } else {
                    Vec::new()
                };
                (TypeKind::Interface { interfaces, fields }, directives)
            }
            "union" => {
                let directives = self.parse_directives()?;
                let members = self.parse_union_members()?;
                (TypeKind::Union { members }, directives)
            }
            "enum" => {
                let directives = self.parse_directives()?;
                let values = self.parse_enum_values()?;
                (TypeKind::Enum { values }, directives)
            }
            "input" => {
                let directives = self.parse_directives()?;
                self.expect_punct('{')?;
                let mut fields = Vec::new();
                while !self.check_punct('}') {
                    fields.push(self.parse_input_value_def()?);
                }
                self.expect_punct('}')?;
                (TypeKind::InputObject { fields }, directives)
            }
            other => {
                return Err(ParseError {
                    message: format!("Unexpected definition keyword `{other}`"),
                    pos,
                    end: self.prev_end,
                });
            }
        };
        Ok(TypeDef {
            name,
            description: None,
            kind,
            directives,
            pos,
            end: self.prev_end,
            extend,
        })
    }

    fn parse_variable_defs(&mut self) -> Result<Vec<VariableDef>, ParseError> {
        let mut variables = Vec::new();
        self.expect_punct('(')?;
        while !self.check_punct(')') {
            let pos = self.peek().pos;
            self.expect_punct('$')?;
            let name = self.expect_name()?;
            self.expect_punct(':')?;
            let ty = self.parse_type_ref()?;
            let default = if self.eat_punct('=') {
                Some(self.parse_value()?)
            } else {
                None
            };
            let _directives = self.parse_directives()?;
            variables.push(VariableDef {
                name,
                ty,
                default,
                pos,
            });
        }
        self.expect_punct(')')?;
        Ok(variables)
    }

    fn parse_selection_set(&mut self) -> Result<Vec<Selection>, ParseError> {
        self.push_depth()?;
        let result = (|| {
            self.expect_punct('{')?;
            let mut selections = Vec::new();
            while !self.check_punct('}') {
                if self.at_eof() {
                    return Err(self.error("Unterminated selection set".to_string()));
                }
                selections.push(self.parse_selection()?);
            }
            self.expect_punct('}')?;
            Ok(selections)
        })();
        self.pop_depth();
        result
    }

    fn parse_selection(&mut self) -> Result<Selection, ParseError> {
        let pos = self.peek().pos;
        if self.peek_kind() == &TokenKind::Spread {
            self.bump();
            if self.eat_name("on") {
                let type_condition = Some(self.expect_name()?);
                let _directives = self.parse_directives()?;
                let selections = self.parse_selection_set()?;
                return Ok(Selection::InlineFragment {
                    type_condition,
                    selections,
                    pos,
                });
            }
            if self.check_punct('{') || self.check_punct('@') {
                let _directives = self.parse_directives()?;
                let selections = self.parse_selection_set()?;
                return Ok(Selection::InlineFragment {
                    type_condition: None,
                    selections,
                    pos,
                });
            }
            let name = self.expect_name()?;
            let _directives = self.parse_directives()?;
            return Ok(Selection::FragmentSpread { name, pos });
        }
        let first = self.expect_name()?;
        let (alias, name) = if self.eat_punct(':') {
            (Some(first), self.expect_name()?)
        } else {
            (None, first)
        };
        let mut args = Vec::new();
        if self.eat_punct('(') {
            while !self.check_punct(')') {
                let arg_name = self.expect_name()?;
                self.expect_punct(':')?;
                args.push((arg_name, self.parse_value()?));
            }
            self.expect_punct(')')?;
        }
        let directives = self.parse_directives()?;
        let selections = if self.check_punct('{') {
            self.parse_selection_set()?
        } else {
            Vec::new()
        };
        Ok(Selection::Field(FieldSelection {
            alias,
            name,
            args,
            directives,
            selections,
            pos,
            end: self.prev_end,
        }))
    }

    /// Parses one executable definition. Exactly one side of the returned
    /// pair is set.
    fn parse_executable_definition(
        &mut self,
    ) -> Result<(Option<ExecutableOperation>, Option<FragmentDef>), ParseError> {
        let pos = self.peek().pos;
        if self.check_punct('{') {
            let selections = self.parse_selection_set()?;
            return Ok((
                Some(ExecutableOperation {
                    kind: "query".to_string(),
                    name: None,
                    variables: Vec::new(),
                    selections,
                    pos,
                    end: self.prev_end,
                }),
                None,
            ));
        }
        let keyword = self.expect_name()?;
        if keyword == "fragment" {
            let name = self.expect_name()?;
            self.expect_name_is("on")?;
            let type_condition = self.expect_name()?;
            let _directives = self.parse_directives()?;
            let selections = self.parse_selection_set()?;
            return Ok((
                None,
                Some(FragmentDef {
                    name,
                    type_condition,
                    selections,
                    pos,
                    end: self.prev_end,
                }),
            ));
        }
        if !matches!(keyword.as_str(), "query" | "mutation" | "subscription") {
            return Err(ParseError {
                message: format!("Unexpected definition keyword `{keyword}`"),
                pos,
                end: self.prev_end,
            });
        }
        let name = if matches!(self.peek_kind(), TokenKind::Name) {
            Some(self.bump().text)
        } else {
            None
        };
        let variables = if self.check_punct('(') {
            self.parse_variable_defs()?
        } else {
            Vec::new()
        };
        let _directives = self.parse_directives()?;
        let selections = self.parse_selection_set()?;
        Ok((
            Some(ExecutableOperation {
                kind: keyword,
                name,
                variables,
                selections,
                pos,
                end: self.prev_end,
            }),
            None,
        ))
    }

    pub fn parse_document(&mut self) -> Result<SchemaDoc, ParseError> {
        let mut document = SchemaDoc::default();
        while !self.at_eof() {
            let description = self.take_description();
            if self.at_eof() {
                break;
            }
            if self.check_punct('{')
                || self.check_name("query")
                || self.check_name("mutation")
                || self.check_name("subscription")
                || self.check_name("fragment")
            {
                let (operation, fragment) = self.parse_executable_definition()?;
                if let Some(operation) = operation {
                    document.operations.push(operation);
                }
                if let Some(fragment) = fragment {
                    document.fragments.push(fragment);
                }
                continue;
            }
            if self.check_name("extend") {
                self.bump();
                if self.check_name("schema") {
                    self.bump();
                    document.schema = Some(self.parse_schema_def()?);
                    continue;
                }
                let mut definition = self.parse_type_definition(true)?;
                definition.description = description;
                document.types.push(definition);
                continue;
            }
            if self.check_name("schema") {
                self.bump();
                document.schema = Some(self.parse_schema_def()?);
                continue;
            }
            if self.check_name("directive") {
                self.bump();
                let mut definition = self.parse_directive_def()?;
                definition.description = description;
                document.directives.push(definition);
                continue;
            }
            match self.peek().text.as_str() {
                "type" | "interface" | "union" | "enum" | "input" | "scalar" => {
                    let mut definition = self.parse_type_definition(false)?;
                    definition.description = description;
                    document.types.push(definition);
                }
                other => {
                    return Err(self.error(format!("Unexpected token `{other}`")));
                }
            }
        }
        document.comments = std::mem::take(&mut self.comments);
        Ok(document)
    }
}

pub fn parse_sdl(source: &str) -> Result<SchemaDoc, ParseError> {
    Parser::new(source).parse_document()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_types_fields_arguments_and_descriptions() {
        let source = r#"
"""The root query."""
type Query implements Node & Other @tag(name: "root") {
  "Fetch a user."
  user(id: ID!, limit: Int = 10): User
  users: [User!]!
}

interface Node { id: ID! }

type User { id: ID! name: String @deprecated(reason: "use fullName") }

union Search = User | Post

enum Role { ADMIN USER }

input Filter { name: String active: Boolean = true }

scalar DateTime

directive @tag(name: String) repeatable on OBJECT | FIELD_DEFINITION
"#;
        let document = parse_sdl(source).expect("parses");
        assert_eq!(document.types.len(), 7);
        let query = document
            .types
            .iter()
            .find(|ty| ty.name == "Query")
            .expect("query");
        assert_eq!(query.description.as_deref(), Some("The root query."));
        match &query.kind {
            TypeKind::Object { interfaces, fields } => {
                assert_eq!(interfaces, &["Node", "Other"]);
                assert_eq!(fields.len(), 2);
                assert_eq!(fields[0].name, "user");
                assert_eq!(fields[0].args.len(), 2);
                assert_eq!(fields[0].args[1].default.as_deref(), Some("10"));
                assert_eq!(fields[1].ty.to_string(), "[User!]!");
            }
            other => panic!("unexpected kind {other:?}"),
        }
        assert_eq!(document.directives.len(), 1);
        assert!(document.directives[0].repeatable);
    }

    #[test]
    fn parses_schema_definition_and_extensions() {
        let document = parse_sdl(
            "schema { query: Root }\ntype Root { a: String }\nextend type Root { b: Int }",
        )
        .expect("parses");
        assert_eq!(
            document.schema.as_ref().unwrap().query.as_deref(),
            Some("Root")
        );
        assert_eq!(document.types.len(), 2);
        assert!(document.types[1].extend);
    }

    #[test]
    fn parses_executable_definitions() {
        let document = parse_sdl(
            "type Query { hello: String }\nquery Hello($name: String = \"x\") { hello user(id: 1) { id } }\nfragment F on Query { hello }",
        )
        .expect("parses");
        assert_eq!(document.types.len(), 1);
        assert_eq!(document.operations.len(), 1);
        assert_eq!(document.fragments.len(), 1);
        let operation = &document.operations[0];
        assert_eq!(operation.kind, "query");
        assert_eq!(operation.name.as_deref(), Some("Hello"));
        assert_eq!(operation.variables.len(), 1);
        assert_eq!(operation.variables[0].name, "name");
        assert_eq!(operation.selections.len(), 2);
        let rendered = operation.to_query();
        assert!(rendered.starts_with("query Hello($name: String = \"x\")"));
        assert!(rendered.contains("user(id: 1)"));
        assert!(rendered.contains("id"));
        assert_eq!(document.fragments[0].type_condition, "Query");
    }

    #[test]
    fn reports_parse_errors_with_positions() {
        let error = parse_sdl("type Query { broken: }").expect_err("fails");
        assert_eq!(error.pos.line, 0);
        assert!(error.pos.column > 0);
    }

    #[test]
    fn parses_block_string_descriptions() {
        let document =
            parse_sdl("\"\"\"\n  Multi\n  line\n\"\"\"\ntype Query { a: String }").expect("parses");
        assert_eq!(
            document.types[0].description.as_deref(),
            Some("Multi\nline")
        );
    }

    #[test]
    fn dedents_block_strings_with_multibyte_utf8_without_panicking() {
        let document =
            parse_sdl("\"\"\"\n\u{00A0}\u{00A0}日本語\n  é\n\"\"\"\ntype Query { a: String }")
                .expect("parses");
        assert!(document.types[0].description.is_some());
    }

    #[test]
    fn parses_untyped_inline_fragments_and_preserves_directive_args() {
        let document = parse_sdl(
            "query Q($flag: Boolean!) { user { ... @include(if: $flag) { id } name @skip(if: $flag) } }",
        )
        .expect("parses");
        let rendered = document.operations[0].to_query();
        assert!(rendered.contains("@skip(if: $flag)"), "{rendered}");
        assert!(rendered.contains("... {"), "{rendered}");
    }

    #[test]
    fn rejects_excessively_nested_graphql_inputs() {
        let nested_list = format!(
            "type Query {{ x: {}String{} }}",
            "[".repeat(80),
            "]".repeat(80)
        );
        assert!(parse_sdl(&nested_list).is_err());
    }
}
