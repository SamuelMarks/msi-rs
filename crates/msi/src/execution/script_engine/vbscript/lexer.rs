//! Case-insensitive lexical scanner (`VbLexer`, `VbToken`, `VbTokenKind`) for `VBScript`.

use crate::error::{MsiError, Result};

/// ASCII line-feed character (`0x0A`).
const LF: char = 10 as char;
/// ASCII carriage-return character (`0x0D`).
const CR: char = 13 as char;
/// ASCII horizontal tab character (`0x09`).
const TAB: char = 9 as char;
/// ASCII single-quote comment character (`0x27`).
const SQUOTE: char = 39 as char;
/// ASCII backslash integer-division character (`0x5C`).
const BACKSLASH: char = 92 as char;

/// Token kinds for `VBScript`.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum VbTokenKind {
    /// Identifier name.
    Identifier(String),
    /// Integer literal.
    Integer(i64),
    /// String literal.
    StringLiteral(String),
    /// `Dim` keyword.
    KeywordDim,
    /// `Set` keyword.
    KeywordSet,
    /// `Sub` keyword.
    KeywordSub,
    /// `End` keyword.
    KeywordEnd,
    /// `Function` keyword.
    KeywordFunction,
    /// `Call` keyword.
    KeywordCall,
    /// `If` keyword.
    KeywordIf,
    /// `Then` keyword.
    KeywordThen,
    /// `ElseIf` keyword.
    KeywordElseIf,
    /// `Else` keyword.
    KeywordElse,
    /// `While` keyword.
    KeywordWhile,
    /// `Wend` keyword.
    KeywordWend,
    /// `Do` keyword.
    KeywordDo,
    /// `Loop` keyword.
    KeywordLoop,
    /// `Until` keyword.
    KeywordUntil,
    /// `For` keyword.
    KeywordFor,
    /// `To` keyword.
    KeywordTo,
    /// `Step` keyword.
    KeywordStep,
    /// `Next` keyword.
    KeywordNext,
    /// `Exit` keyword.
    KeywordExit,
    /// `True` keyword.
    KeywordTrue,
    /// `False` keyword.
    KeywordFalse,
    /// `Empty` keyword.
    KeywordEmpty,
    /// `Null` keyword.
    KeywordNull,
    /// `Nothing` keyword.
    KeywordNothing,
    /// `On` keyword.
    KeywordOn,
    /// `Error` keyword.
    KeywordError,
    /// `Resume` keyword.
    KeywordResume,
    /// `Goto` keyword.
    KeywordGoto,
    /// `Not` keyword.
    KeywordNot,
    /// `And` keyword.
    KeywordAnd,
    /// `Or` keyword.
    KeywordOr,
    /// `Xor` keyword.
    KeywordXor,
    /// `Mod` keyword.
    KeywordMod,
    /// `+` operator.
    Plus,
    /// `-` operator.
    Minus,
    /// `*` operator.
    Star,
    /// `/` operator.
    Slash,
    /// Integer division backslash operator.
    Backslash,
    /// `&` string concatenation operator.
    Ampersand,
    /// `=` equality / assignment operator.
    Equal,
    /// `<>` inequality operator.
    NotEqual,
    /// `<` less-than operator.
    Less,
    /// `<=` less-than-or-equal operator.
    LessEqual,
    /// `>` greater-than operator.
    Greater,
    /// `>=` greater-than-or-equal operator.
    GreaterEqual,
    /// `(` opening parenthesis.
    LeftParen,
    /// `)` closing parenthesis.
    RightParen,
    /// `,` comma separator.
    Comma,
    /// `.` dot member access operator.
    Dot,
    /// `:` colon statement separator.
    Colon,
    /// Newline statement separator.
    Newline,
    /// End-of-file sentinel.
    Eof,
}

/// Token tagged with line and column.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct VbToken {
    /// Token kind.
    pub(super) kind: VbTokenKind,
    /// 1-based line number.
    pub(super) line: usize,
    /// 1-based column number.
    pub(super) col: usize,
}

/// Lexer for scanning `VBScript` source text.
pub(super) struct VbLexer<'a> {
    /// Character buffer.
    chars: Vec<char>,
    /// Current position index.
    pos: usize,
    /// 1-based line number.
    line: usize,
    /// 1-based column number.
    col: usize,
    /// Phantom data lifetime marker.
    _marker: std::marker::PhantomData<&'a ()>,
}

impl<'a> VbLexer<'a> {
    /// Creates a new [`VbLexer`].
    ///
    /// # Arguments
    ///
    /// * `input` - Source script text.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    pub(super) fn new(input: &'a str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
            _marker: std::marker::PhantomData,
        }
    }

    /// Peeks at the current character without advancing.
    ///
    /// # Returns
    ///
    /// `Some(char)` if found, or `None` at EOF.
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    /// Advances by one character, updating 1-based line and column coordinates.
    ///
    /// # Returns
    ///
    /// `Some(char)` if found, or `None` at EOF.
    fn advance(&mut self) -> Option<char> {
        let ch = self.chars.get(self.pos).copied()?;
        self.pos = self.pos.saturating_add(1);
        if ch == LF {
            self.line = self.line.saturating_add(1);
            self.col = 1;
        } else {
            self.col = self.col.saturating_add(1);
        }
        Some(ch)
    }

    /// Skips inline whitespace, `_` line continuations, and `'` single-line comments.
    fn skip_whitespace_inline(&mut self) {
        while let Some(ch) = self.peek() {
            if ch == ' ' || ch == TAB || ch == CR {
                self.advance();
            } else if ch == '_' && self.chars.get(self.pos.saturating_add(1)) == Some(&LF) {
                self.advance();
                self.advance();
            } else if ch == SQUOTE {
                self.skip_to_newline();
            } else {
                break;
            }
        }
    }

    /// Advances up to (but not consuming) the next LF newline character.
    fn skip_to_newline(&mut self) {
        while let Some(c) = self.advance() {
            if c == LF {
                self.pos = self.pos.saturating_sub(1);
                self.col = 1;
                break;
            }
        }
    }

    /// Reads a string literal bounded by `"` (handling `""` escapes).
    ///
    /// # Arguments
    ///
    /// * `start_line` - 1-based starting line number.
    /// * `start_col` - 1-based starting column number.
    ///
    /// # Returns
    ///
    /// Unescaped [`VbTokenKind::StringLiteral`] [`VbToken`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if unterminated.
    fn read_string(&mut self, start_line: usize, start_col: usize) -> Result<VbToken> {
        let mut text = String::new();
        while let Some(ch) = self.advance() {
            if ch == '"' {
                if self.peek() == Some('"') {
                    self.advance();
                    text.push('"');
                } else {
                    return Ok(VbToken {
                        kind: VbTokenKind::StringLiteral(text),
                        line: start_line,
                        col: start_col,
                    });
                }
            } else {
                text.push(ch);
            }
        }
        Err(MsiError::ScriptRuntimeError {
            line: start_line,
            col: start_col,
            message: "Unterminated string literal in VBScript".to_string(),
        })
    }

    /// Scans an ASCII integer literal into [`VbTokenKind::Integer`].
    ///
    /// # Arguments
    ///
    /// * `start_line` - 1-based starting line number.
    /// * `start_col` - 1-based starting column number.
    ///
    /// # Returns
    ///
    /// Parsed integer [`VbToken`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on `i64` overflow.
    fn read_integer(&mut self, start_line: usize, start_col: usize) -> Result<VbToken> {
        let mut num_str = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                num_str.push(c);
                self.advance();
            } else {
                break;
            }
        }
        let n = num_str
            .parse::<i64>()
            .map_err(|_| MsiError::ScriptRuntimeError {
                line: start_line,
                col: start_col,
                message: format!("Invalid integer: {num_str}"),
            })?;
        Ok(VbToken {
            kind: VbTokenKind::Integer(n),
            line: start_line,
            col: start_col,
        })
    }

    /// Classifies an ASCII identifier or case-insensitive keyword (`None` when `Rem` comment was skipped).
    ///
    /// # Arguments
    ///
    /// * `start_line` - 1-based starting line number.
    /// * `start_col` - 1-based starting column number.
    ///
    /// # Returns
    ///
    /// `Some(VbToken)` for keywords/identifiers, or `None` if `Rem` comment consumed to end-of-line.
    fn read_word(&mut self, start_line: usize, start_col: usize) -> Option<VbToken> {
        let mut ident = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '_' {
                ident.push(c);
                self.advance();
            } else {
                break;
            }
        }
        let lower = ident.to_ascii_lowercase();
        if lower == "rem" {
            self.skip_to_newline();
            return None;
        }
        let kind = classify_keyword(&lower).unwrap_or(VbTokenKind::Identifier(ident));
        Some(VbToken {
            kind,
            line: start_line,
            col: start_col,
        })
    }

    /// Scans an operator or punctuation token starting with `ch`.
    ///
    /// # Arguments
    ///
    /// * `ch` - Already-consumed character.
    /// * `start_line` - 1-based starting line number.
    /// * `start_col` - 1-based starting column number.
    ///
    /// # Returns
    ///
    /// Corresponding [`VbTokenKind`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on unsupported characters.
    fn read_operator(
        &mut self,
        ch: char,
        start_line: usize,
        start_col: usize,
    ) -> Result<VbTokenKind> {
        match ch {
            '+' => Ok(VbTokenKind::Plus),
            '-' => Ok(VbTokenKind::Minus),
            '*' => Ok(VbTokenKind::Star),
            '/' => Ok(VbTokenKind::Slash),
            c if c == BACKSLASH => Ok(VbTokenKind::Backslash),
            '&' => Ok(VbTokenKind::Ampersand),
            '=' => Ok(VbTokenKind::Equal),
            '<' if self.peek() == Some('>') => {
                self.advance();
                Ok(VbTokenKind::NotEqual)
            }
            '<' if self.peek() == Some('=') => {
                self.advance();
                Ok(VbTokenKind::LessEqual)
            }
            '<' => Ok(VbTokenKind::Less),
            '>' if self.peek() == Some('=') => {
                self.advance();
                Ok(VbTokenKind::GreaterEqual)
            }
            '>' => Ok(VbTokenKind::Greater),
            '(' => Ok(VbTokenKind::LeftParen),
            ')' => Ok(VbTokenKind::RightParen),
            ',' => Ok(VbTokenKind::Comma),
            '.' => Ok(VbTokenKind::Dot),
            ':' => Ok(VbTokenKind::Colon),
            other => Err(MsiError::ScriptRuntimeError {
                line: start_line,
                col: start_col,
                message: format!("Unexpected character in VBScript: '{other}'"),
            }),
        }
    }

    /// Scans the next token.
    ///
    /// # Returns
    ///
    /// Next lexical [`VbToken`] (including [`VbTokenKind::Newline`] and [`VbTokenKind::Eof`]).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed literals or unknown symbols.
    fn next_token(&mut self) -> Result<VbToken> {
        loop {
            self.skip_whitespace_inline();
            let start_line = self.line;
            let start_col = self.col;

            let Some(ch) = self.peek() else {
                return Ok(VbToken {
                    kind: VbTokenKind::Eof,
                    line: start_line,
                    col: start_col,
                });
            };

            if ch == LF {
                self.advance();
                return Ok(VbToken {
                    kind: VbTokenKind::Newline,
                    line: start_line,
                    col: start_col,
                });
            }
            if ch == '"' {
                self.advance();
                return self.read_string(start_line, start_col);
            }
            if ch.is_ascii_digit() {
                return self.read_integer(start_line, start_col);
            }
            if ch.is_ascii_alphabetic() || ch == '_' {
                if let Some(tok) = self.read_word(start_line, start_col) {
                    return Ok(tok);
                }
                continue;
            }

            self.advance();
            let kind = self.read_operator(ch, start_line, start_col)?;
            return Ok(VbToken {
                kind,
                line: start_line,
                col: start_col,
            });
        }
    }

    /// Tokenizes the entire input.
    ///
    /// # Returns
    ///
    /// `Ok` containing the collected [`VbToken`] items ending with [`VbTokenKind::Eof`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on any lexical error.
    pub(super) fn tokenize_all(&mut self) -> Result<Vec<VbToken>> {
        let mut tokens = Vec::new();
        loop {
            let tok = self.next_token()?;
            let is_eof = tok.kind == VbTokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        Ok(tokens)
    }
}

/// Maps a lowercased `VBScript` word to its reserved [`VbTokenKind`] if applicable.
///
/// # Arguments
///
/// * `lower` - Lowercased identifier text.
///
/// # Returns
///
/// `Some(VbTokenKind)` for reserved keywords; `None` for ordinary identifiers.
fn classify_keyword(lower: &str) -> Option<VbTokenKind> {
    match lower {
        "dim" => Some(VbTokenKind::KeywordDim),
        "set" => Some(VbTokenKind::KeywordSet),
        "sub" => Some(VbTokenKind::KeywordSub),
        "end" => Some(VbTokenKind::KeywordEnd),
        "function" => Some(VbTokenKind::KeywordFunction),
        "call" => Some(VbTokenKind::KeywordCall),
        "if" => Some(VbTokenKind::KeywordIf),
        "then" => Some(VbTokenKind::KeywordThen),
        "elseif" => Some(VbTokenKind::KeywordElseIf),
        "else" => Some(VbTokenKind::KeywordElse),
        "while" => Some(VbTokenKind::KeywordWhile),
        "wend" => Some(VbTokenKind::KeywordWend),
        "do" => Some(VbTokenKind::KeywordDo),
        "loop" => Some(VbTokenKind::KeywordLoop),
        "until" => Some(VbTokenKind::KeywordUntil),
        "for" => Some(VbTokenKind::KeywordFor),
        "to" => Some(VbTokenKind::KeywordTo),
        "step" => Some(VbTokenKind::KeywordStep),
        "next" => Some(VbTokenKind::KeywordNext),
        "exit" => Some(VbTokenKind::KeywordExit),
        "true" => Some(VbTokenKind::KeywordTrue),
        "false" => Some(VbTokenKind::KeywordFalse),
        "empty" => Some(VbTokenKind::KeywordEmpty),
        "null" => Some(VbTokenKind::KeywordNull),
        "nothing" => Some(VbTokenKind::KeywordNothing),
        "on" => Some(VbTokenKind::KeywordOn),
        "error" => Some(VbTokenKind::KeywordError),
        "resume" => Some(VbTokenKind::KeywordResume),
        "goto" => Some(VbTokenKind::KeywordGoto),
        "not" => Some(VbTokenKind::KeywordNot),
        "and" => Some(VbTokenKind::KeywordAnd),
        "or" => Some(VbTokenKind::KeywordOr),
        "xor" => Some(VbTokenKind::KeywordXor),
        "mod" => Some(VbTokenKind::KeywordMod),
        _ => None,
    }
}
