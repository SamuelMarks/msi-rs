//! Lexical scanner (`Lexer`, `Token`, `TokenKind`) for ECMAScript / `JScript` source code.

use crate::error::{MsiError, Result};

/// ASCII line-feed character (`0x0A`).
const LF: char = 10 as char;
/// ASCII carriage-return character (`0x0D`).
const CR: char = 13 as char;
/// ASCII horizontal tab character (`0x09`).
const TAB: char = 9 as char;
/// ASCII double-quote character (`0x22`).
const DQUOTE: char = 34 as char;
/// ASCII single-quote character (`0x27`).
const SQUOTE: char = 39 as char;
/// ASCII backslash character (`0x5C`).
const BACKSLASH: char = 92 as char;

/// Token types produced by the `JScript` lexer.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum TokenKind {
    /// Identifier name.
    Identifier(String),
    /// Numeric literal.
    Number(f64),
    /// String literal.
    StringLiteral(String),
    /// `var` keyword.
    KeywordVar,
    /// `let` keyword.
    KeywordLet,
    /// `if` keyword.
    KeywordIf,
    /// `else` keyword.
    KeywordElse,
    /// `while` keyword.
    KeywordWhile,
    /// `for` keyword.
    KeywordFor,
    /// `function` keyword.
    KeywordFunction,
    /// `return` keyword.
    KeywordReturn,
    /// `true` keyword.
    KeywordTrue,
    /// `false` keyword.
    KeywordFalse,
    /// `null` keyword.
    KeywordNull,
    /// `undefined` keyword.
    KeywordUndefined,
    /// `+` operator.
    Plus,
    /// `-` operator.
    Minus,
    /// `*` operator.
    Star,
    /// `/` operator.
    Slash,
    /// `%` operator.
    Percent,
    /// `=` assignment operator.
    Equal,
    /// `==` equality operator.
    EqualEqual,
    /// `===` strict equality operator.
    EqualEqualEqual,
    /// `!=` inequality operator.
    NotEqual,
    /// `!==` strict inequality operator.
    NotEqualEqual,
    /// `<` less-than operator.
    Less,
    /// `<=` less-than-or-equal operator.
    LessEqual,
    /// `>` greater-than operator.
    Greater,
    /// `>=` greater-than-or-equal operator.
    GreaterEqual,
    /// `&&` logical AND operator.
    AmpAmp,
    /// `||` logical OR operator.
    PipePipe,
    /// `!` logical NOT operator.
    Bang,
    /// `+=` compound add operator.
    PlusEqual,
    /// `-=` compound subtract operator.
    MinusEqual,
    /// `++` increment operator.
    PlusPlus,
    /// `--` decrement operator.
    MinusMinus,
    /// `?` ternary conditional operator.
    Question,
    /// `:` colon punctuation.
    Colon,
    /// `(` opening parenthesis.
    LeftParen,
    /// `)` closing parenthesis.
    RightParen,
    /// `{` opening brace.
    LeftBrace,
    /// `}` closing brace.
    RightBrace,
    /// `[` opening bracket.
    LeftBracket,
    /// `]` closing bracket.
    RightBracket,
    /// `;` semicolon punctuation.
    Semicolon,
    /// `,` comma punctuation.
    Comma,
    /// `.` dot member access operator.
    Dot,
    /// End-of-file sentinel.
    Eof,
}

/// Positioned token with 1-based line and column information.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Token {
    /// Token classification.
    pub(super) kind: TokenKind,
    /// 1-based line number.
    pub(super) line: usize,
    /// 1-based column number.
    pub(super) col: usize,
}

/// Lexer for scanning ECMAScript / `JScript` source code into tokens.
pub(super) struct Lexer<'a> {
    /// Characters in source string.
    chars: Vec<char>,
    /// Current character index.
    pos: usize,
    /// Current 1-based line number.
    line: usize,
    /// Current 1-based column number.
    col: usize,
    /// Phantom data binding lifetime.
    _marker: std::marker::PhantomData<&'a ()>,
}

impl<'a> Lexer<'a> {
    /// Creates a new [`Lexer`] instance.
    ///
    /// # Arguments
    ///
    /// * `input` - Source script string slice.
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

    /// Peeks at the current character without consuming it.
    ///
    /// # Returns
    ///
    /// `Some(char)` if found, or `None` if at EOF.
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    /// Consumes and returns the current character, advancing line/column coordinates.
    ///
    /// # Returns
    ///
    /// `Some(char)` if found, or `None` if at EOF.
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

    /// Skips whitespace characters and `//` or `/* ... */` comments.
    fn skip_whitespace_and_comments(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.advance();
            } else if ch == '/' && self.chars.get(self.pos.saturating_add(1)) == Some(&'/') {
                while let Some(c) = self.advance() {
                    if c == LF {
                        break;
                    }
                }
            } else if ch == '/' && self.chars.get(self.pos.saturating_add(1)) == Some(&'*') {
                self.advance();
                self.advance();
                while let Some(c) = self.advance() {
                    if c == '*' && self.peek() == Some('/') {
                        self.advance();
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    /// Reads a string literal bounded by `quote` (`"` or `'`).
    ///
    /// # Arguments
    ///
    /// * `quote` - Opening delimiter character to match at the end of the literal.
    /// * `start_line` - 1-based starting line number.
    /// * `start_col` - 1-based starting column number.
    ///
    /// # Returns
    ///
    /// Unescaped [`TokenKind::StringLiteral`] [`Token`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if the string or escape sequence is unterminated.
    fn read_string(&mut self, quote: char, start_line: usize, start_col: usize) -> Result<Token> {
        let mut text = String::new();
        while let Some(ch) = self.advance() {
            if ch == quote {
                return Ok(Token {
                    kind: TokenKind::StringLiteral(text),
                    line: start_line,
                    col: start_col,
                });
            }
            if ch == BACKSLASH {
                match self.advance() {
                    Some('n') => text.push(LF),
                    Some('t') => text.push(TAB),
                    Some('r') => text.push(CR),
                    Some(c) if c == DQUOTE => text.push(DQUOTE),
                    Some(c) if c == SQUOTE => text.push(SQUOTE),
                    Some(c) if c == BACKSLASH => text.push(BACKSLASH),
                    Some(c) => text.push(c),
                    None => {
                        return Err(MsiError::ScriptRuntimeError {
                            line: self.line,
                            col: self.col,
                            message: "Unterminated string escape sequence".to_string(),
                        });
                    }
                }
            } else {
                text.push(ch);
            }
        }
        Err(MsiError::ScriptRuntimeError {
            line: start_line,
            col: start_col,
            message: "Unterminated string literal in script".to_string(),
        })
    }

    /// Scans an integer or floating-point numeric literal.
    ///
    /// # Arguments
    ///
    /// * `start_line` - 1-based starting line number.
    /// * `start_col` - 1-based starting column number.
    ///
    /// # Returns
    ///
    /// [`TokenKind::Number`] [`Token`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if `f64` parsing fails (e.g. multiple decimal points).
    fn read_number(&mut self, start_line: usize, start_col: usize) -> Result<Token> {
        let mut num_str = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '.' {
                num_str.push(c);
                self.advance();
            } else {
                break;
            }
        }
        let n = num_str
            .parse::<f64>()
            .map_err(|_| MsiError::ScriptRuntimeError {
                line: start_line,
                col: start_col,
                message: format!("Invalid numeric literal: {num_str}"),
            })?;
        Ok(Token {
            kind: TokenKind::Number(n),
            line: start_line,
            col: start_col,
        })
    }

    /// Scans an identifier or reserved keyword.
    ///
    /// # Arguments
    ///
    /// * `start_line` - 1-based starting line number.
    /// * `start_col` - 1-based starting column number.
    ///
    /// # Returns
    ///
    /// Identifier or keyword [`Token`].
    fn read_identifier_or_keyword(&mut self, start_line: usize, start_col: usize) -> Token {
        let mut ident = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '_' || c == '$' {
                ident.push(c);
                self.advance();
            } else {
                break;
            }
        }
        let kind = match ident.as_str() {
            "var" => TokenKind::KeywordVar,
            "let" => TokenKind::KeywordLet,
            "if" => TokenKind::KeywordIf,
            "else" => TokenKind::KeywordElse,
            "while" => TokenKind::KeywordWhile,
            "for" => TokenKind::KeywordFor,
            "function" => TokenKind::KeywordFunction,
            "return" => TokenKind::KeywordReturn,
            "true" => TokenKind::KeywordTrue,
            "false" => TokenKind::KeywordFalse,
            "null" => TokenKind::KeywordNull,
            "undefined" => TokenKind::KeywordUndefined,
            _ => TokenKind::Identifier(ident),
        };
        Token {
            kind,
            line: start_line,
            col: start_col,
        }
    }

    /// Scans an operator or punctuation token starting with `ch`.
    ///
    /// # Arguments
    ///
    /// * `ch` - Already-consumed leading operator/punctuation character.
    /// * `start_line` - 1-based starting line number.
    /// * `start_col` - 1-based starting column number.
    ///
    /// # Returns
    ///
    /// Resolved [`TokenKind`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on unsupported single `&`/`|` or unknown characters.
    fn read_operator_or_punct(
        &mut self,
        ch: char,
        start_line: usize,
        start_col: usize,
    ) -> Result<TokenKind> {
        match ch {
            '+' if self.peek() == Some('+') => {
                self.advance();
                Ok(TokenKind::PlusPlus)
            }
            '+' if self.peek() == Some('=') => {
                self.advance();
                Ok(TokenKind::PlusEqual)
            }
            '+' => Ok(TokenKind::Plus),
            '-' if self.peek() == Some('-') => {
                self.advance();
                Ok(TokenKind::MinusMinus)
            }
            '-' if self.peek() == Some('=') => {
                self.advance();
                Ok(TokenKind::MinusEqual)
            }
            '-' => Ok(TokenKind::Minus),
            '*' => Ok(TokenKind::Star),
            '/' => Ok(TokenKind::Slash),
            '%' => Ok(TokenKind::Percent),
            '=' => Ok(self.read_equal_operator()),
            '!' => Ok(self.read_bang_operator()),
            '<' if self.peek() == Some('=') => {
                self.advance();
                Ok(TokenKind::LessEqual)
            }
            '<' => Ok(TokenKind::Less),
            '>' if self.peek() == Some('=') => {
                self.advance();
                Ok(TokenKind::GreaterEqual)
            }
            '>' => Ok(TokenKind::Greater),
            '&' if self.peek() == Some('&') => {
                self.advance();
                Ok(TokenKind::AmpAmp)
            }
            '&' => Err(MsiError::ScriptRuntimeError {
                line: start_line,
                col: start_col,
                message: "Unexpected single '&' operator".to_string(),
            }),
            '|' if self.peek() == Some('|') => {
                self.advance();
                Ok(TokenKind::PipePipe)
            }
            '|' => Err(MsiError::ScriptRuntimeError {
                line: start_line,
                col: start_col,
                message: "Unexpected single '|' operator".to_string(),
            }),
            '?' => Ok(TokenKind::Question),
            ':' => Ok(TokenKind::Colon),
            '(' => Ok(TokenKind::LeftParen),
            ')' => Ok(TokenKind::RightParen),
            '{' => Ok(TokenKind::LeftBrace),
            '}' => Ok(TokenKind::RightBrace),
            '[' => Ok(TokenKind::LeftBracket),
            ']' => Ok(TokenKind::RightBracket),
            ';' => Ok(TokenKind::Semicolon),
            ',' => Ok(TokenKind::Comma),
            '.' => Ok(TokenKind::Dot),
            other => Err(MsiError::ScriptRuntimeError {
                line: start_line,
                col: start_col,
                message: format!("Unexpected character: '{other}'"),
            }),
        }
    }

    /// Disambiguates `=`, `==`, and `===`.
    ///
    /// # Returns
    ///
    /// Corresponding equality or assignment [`TokenKind`].
    fn read_equal_operator(&mut self) -> TokenKind {
        if self.peek() == Some('=') {
            self.advance();
            if self.peek() == Some('=') {
                self.advance();
                TokenKind::EqualEqualEqual
            } else {
                TokenKind::EqualEqual
            }
        } else {
            TokenKind::Equal
        }
    }

    /// Disambiguates `!`, `!=`, and `!==`.
    ///
    /// # Returns
    ///
    /// Corresponding inequality or logical-not [`TokenKind`].
    fn read_bang_operator(&mut self) -> TokenKind {
        if self.peek() == Some('=') {
            self.advance();
            if self.peek() == Some('=') {
                self.advance();
                TokenKind::NotEqualEqual
            } else {
                TokenKind::NotEqual
            }
        } else {
            TokenKind::Bang
        }
    }

    /// Scans the next token from input.
    ///
    /// # Returns
    ///
    /// Next lexical [`Token`] (or [`TokenKind::Eof`] at end of input).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed literals or unsupported characters.
    fn next_token(&mut self) -> Result<Token> {
        self.skip_whitespace_and_comments();
        let start_line = self.line;
        let start_col = self.col;

        let Some(ch) = self.peek() else {
            return Ok(Token {
                kind: TokenKind::Eof,
                line: start_line,
                col: start_col,
            });
        };

        if ch == DQUOTE || ch == SQUOTE {
            self.advance();
            return self.read_string(ch, start_line, start_col);
        }
        if ch.is_ascii_digit() {
            return self.read_number(start_line, start_col);
        }
        if ch.is_ascii_alphabetic() || ch == '_' || ch == '$' {
            return Ok(self.read_identifier_or_keyword(start_line, start_col));
        }

        self.advance();
        let kind = self.read_operator_or_punct(ch, start_line, start_col)?;
        Ok(Token {
            kind,
            line: start_line,
            col: start_col,
        })
    }

    /// Tokenizes the entire input into a list of tokens ending with [`TokenKind::Eof`].
    ///
    /// # Returns
    ///
    /// `Ok` containing the collected [`Token`] items.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if any lexical error occurs.
    pub(super) fn tokenize_all(&mut self) -> Result<Vec<Token>> {
        let mut tokens = Vec::new();
        loop {
            let tok = self.next_token()?;
            let is_eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        Ok(tokens)
    }
}
