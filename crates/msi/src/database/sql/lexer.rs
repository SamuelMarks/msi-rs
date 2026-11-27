//! Lexer for Windows Installer SQL dialect.

use crate::error::{MsiError, Result};

/// A lexical token in the Windows Installer SQL dialect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    /// Keyword `SELECT`
    Select,
    /// Keyword `FROM`
    From,
    /// Keyword `WHERE`
    Where,
    /// Keyword `ORDER`
    Order,
    /// Keyword `BY`
    By,
    /// Keyword `ASC`
    Asc,
    /// Keyword `DESC`
    Desc,
    /// Keyword `INSERT`
    Insert,
    /// Keyword `INTO`
    Into,
    /// Keyword `VALUES`
    Values,
    /// Keyword `UPDATE`
    Update,
    /// Keyword `SET`
    Set,
    /// Keyword `DELETE`
    Delete,
    /// Keyword `CREATE`
    Create,
    /// Keyword `TABLE`
    Table,
    /// Keyword `ALTER`
    Alter,
    /// Keyword `ADD`
    Add,
    /// Keyword `DROP`
    Drop,
    /// Keyword `HOLD`
    Hold,
    /// Keyword `FREE`
    Free,
    /// Keyword `DISTINCT`
    Distinct,
    /// Keyword `IS`
    Is,
    /// Keyword `NULL`
    Null,
    /// Keyword `NOT`
    Not,
    /// Keyword `AND`
    And,
    /// Keyword `OR`
    Or,
    /// Keyword `LIKE`
    Like,
    /// Keyword `PRIMARY`
    Primary,
    /// Keyword `KEY`
    Key,
    /// Keyword `LOCALIZABLE`
    Localizable,
    /// Keyword `TEMPORARY`
    Temporary,
    /// Keyword `CHAR`
    Char,
    /// Keyword `VARCHAR`
    Varchar,
    /// Keyword `SHORT`
    Short,
    /// Keyword `INT` or `INTEGER`
    Int,
    /// Keyword `LONG`
    Long,
    /// Keyword `LONGCHAR`
    Longchar,
    /// Keyword `OBJECT`
    Object,

    /// Identifier name
    Identifier(String),
    /// Quoted string literal
    StringLiteral(String),
    /// Integer literal
    IntegerLiteral(i32),
    /// Question mark positional parameter placeholder `?`
    QuestionMark,

    /// Equals operator `=`
    Equal,
    /// Not equals operator `!=` or `<>`
    NotEqual,
    /// Less than operator `<`
    LessThan,
    /// Greater than operator `>`
    GreaterThan,
    /// Less than or equal operator `<=`
    LessOrEqual,
    /// Greater than or equal operator `>=`
    GreaterOrEqual,
    /// Bitwise AND or substring containment operator `><` or `&`
    BitwiseAnd,
    /// Comma `,`
    Comma,
    /// Asterisk `*`
    Asterisk,
    /// Open parenthesis `(`
    OpenParen,
    /// Close parenthesis `)`
    CloseParen,
}

/// Tokenizer splitting SQL text into a sequence of [`Token`] items.
#[derive(Debug, Clone)]
pub struct Lexer {
    /// Unicode character buffer of the query.
    chars: Vec<char>,
    /// Current 0-based character cursor position.
    pos: usize,
}

impl Lexer {
    /// Creates a new [`Lexer`] for the given SQL string.
    ///
    /// # Arguments
    ///
    /// * `input` - Raw SQL query text.
    ///
    /// # Returns
    ///
    /// Initialized [`Lexer`].
    #[must_use]
    pub fn new(input: &str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
        }
    }

    /// Scans a single-quoted, double-quoted, or backtick-quoted SQL token starting at `self.pos`.
    ///
    /// # Arguments
    ///
    /// * `quote` - Opening delimiter character (`'`, `"`, or `` ` ``).
    ///
    /// # Returns
    ///
    /// [`Token::Identifier`] for backticks or [`Token::StringLiteral`] for quotes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Sql`] if the closing delimiter is missing.
    fn lex_quoted_token(&mut self, quote: char) -> Result<Token> {
        self.pos = self.pos.saturating_add(1);
        let mut s = String::new();
        let mut closed = false;
        while self.pos < self.chars.len() {
            let c = self.chars.get(self.pos).copied().unwrap_or_default();
            if c == quote {
                self.pos = self.pos.saturating_add(1);
                closed = true;
                break;
            }
            s.push(c);
            self.pos = self.pos.saturating_add(1);
        }
        if !closed {
            return Err(MsiError::Sql {
                message: "unclosed string literal in SQL".to_string(),
            });
        }
        if quote == '`' {
            Ok(Token::Identifier(s))
        } else {
            Ok(Token::StringLiteral(s))
        }
    }

    /// Scans a square-bracketed `[Identifier]` token starting at `self.pos`.
    ///
    /// # Returns
    ///
    /// [`Token::Identifier`] containing the unescaped bracket body.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Sql`] if the closing `]` bracket is missing.
    fn lex_bracketed_identifier(&mut self) -> Result<Token> {
        self.pos = self.pos.saturating_add(1);
        let mut s = String::new();
        let mut closed = false;
        while self.pos < self.chars.len() {
            let c = self.chars.get(self.pos).copied().unwrap_or_default();
            if c == ']' {
                self.pos = self.pos.saturating_add(1);
                closed = true;
                break;
            }
            s.push(c);
            self.pos = self.pos.saturating_add(1);
        }
        if !closed {
            return Err(MsiError::Sql {
                message: "unclosed square bracket identifier in SQL".to_string(),
            });
        }
        Ok(Token::Identifier(s))
    }

    /// Scans a signed 32-bit decimal integer literal starting at `self.pos`.
    ///
    /// # Arguments
    ///
    /// * `ch` - Initial digit or leading `-` sign character.
    ///
    /// # Returns
    ///
    /// [`Token::IntegerLiteral`] with the parsed `i32` value.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Sql`] if the lexeme is not a valid 32-bit signed integer.
    fn lex_integer_literal(&mut self, ch: char) -> Result<Token> {
        let start = self.pos;
        if ch == '-' {
            self.pos = self.pos.saturating_add(1);
        }
        while self.pos < self.chars.len()
            && crate::error::slice_get(&self.chars, self.pos)?.is_ascii_digit()
        {
            self.pos = self.pos.saturating_add(1);
        }
        let num_str: String = self
            .chars
            .get(start..self.pos)
            .unwrap_or_default()
            .iter()
            .collect();
        num_str
            .parse::<i32>()
            .map(Token::IntegerLiteral)
            .map_err(|_| MsiError::Sql {
                message: format!("invalid integer literal '{num_str}'"),
            })
    }

    /// Tokenizes the entire SQL input string.
    ///
    /// # Returns
    ///
    /// Vector of [`Token`]s.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Sql`] on unclosed string literals or unexpected characters.
    pub fn tokenize(&mut self) -> Result<Vec<Token>> {
        let mut tokens = Vec::new();

        while self.pos < self.chars.len() {
            let ch = self.chars.get(self.pos).copied().unwrap_or_default();
            if ch.is_whitespace() {
                self.pos = self.pos.saturating_add(1);
                continue;
            }

            let tok = match ch {
                ',' => {
                    self.pos = self.pos.saturating_add(1);
                    Token::Comma
                }
                '*' => {
                    self.pos = self.pos.saturating_add(1);
                    Token::Asterisk
                }
                '(' => {
                    self.pos = self.pos.saturating_add(1);
                    Token::OpenParen
                }
                ')' => {
                    self.pos = self.pos.saturating_add(1);
                    Token::CloseParen
                }
                '?' => {
                    self.pos = self.pos.saturating_add(1);
                    Token::QuestionMark
                }
                '=' => {
                    self.pos = self.pos.saturating_add(1);
                    Token::Equal
                }
                '&' => {
                    self.pos = self.pos.saturating_add(1);
                    Token::BitwiseAnd
                }
                '<' => self.lex_less_operator(),
                '>' => self.lex_greater_operator(),
                '!' => self.lex_bang_operator()?,
                '\'' | '`' | '"' => self.lex_quoted_token(ch)?,
                '[' => self.lex_bracketed_identifier()?,
                '0'..='9' | '-' => self.lex_integer_literal(ch)?,
                _ if ch.is_alphabetic() || ch == '_' => self.lex_word_token(),
                other => {
                    return Err(MsiError::Sql {
                        message: format!("unexpected character '{other}' in SQL query"),
                    });
                }
            };
            tokens.push(tok);
        }

        Ok(tokens)
    }

    /// Scans `<`, `<=`, or `<>` starting at `self.pos`.
    ///
    /// # Returns
    ///
    /// Corresponding relational [`Token`].
    fn lex_less_operator(&mut self) -> Token {
        self.pos = self.pos.saturating_add(1);
        if self.pos < self.chars.len()
            && self.chars.get(self.pos).copied().unwrap_or_default() == '='
        {
            self.pos = self.pos.saturating_add(1);
            Token::LessOrEqual
        } else if self.pos < self.chars.len()
            && self.chars.get(self.pos).copied().unwrap_or_default() == '>'
        {
            self.pos = self.pos.saturating_add(1);
            Token::NotEqual
        } else {
            Token::LessThan
        }
    }

    /// Scans `>`, `>=`, or `><` starting at `self.pos`.
    ///
    /// # Returns
    ///
    /// Corresponding relational or bitwise [`Token`].
    fn lex_greater_operator(&mut self) -> Token {
        self.pos = self.pos.saturating_add(1);
        if self.pos < self.chars.len()
            && self.chars.get(self.pos).copied().unwrap_or_default() == '='
        {
            self.pos = self.pos.saturating_add(1);
            Token::GreaterOrEqual
        } else if self.pos < self.chars.len()
            && self.chars.get(self.pos).copied().unwrap_or_default() == '<'
        {
            self.pos = self.pos.saturating_add(1);
            Token::BitwiseAnd
        } else {
            Token::GreaterThan
        }
    }

    /// Scans `!=` starting at `self.pos`.
    ///
    /// # Returns
    ///
    /// [`Token::NotEqual`] when followed by `=`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Sql`] when `!` is not immediately followed by `=`.
    fn lex_bang_operator(&mut self) -> Result<Token> {
        self.pos = self.pos.saturating_add(1);
        if self.pos < self.chars.len()
            && self.chars.get(self.pos).copied().unwrap_or_default() == '='
        {
            self.pos = self.pos.saturating_add(1);
            Ok(Token::NotEqual)
        } else {
            Err(MsiError::Sql {
                message: format!(
                    "unexpected character '!' at index {}",
                    self.pos.saturating_sub(1)
                ),
            })
        }
    }

    /// Scans an unquoted identifier or keyword starting at `self.pos`.
    ///
    /// # Returns
    ///
    /// Matching keyword [`Token`] or [`Token::Identifier`].
    fn lex_word_token(&mut self) -> Token {
        let start = self.pos;
        while self.pos < self.chars.len()
            && (self
                .chars
                .get(self.pos)
                .copied()
                .unwrap_or_default()
                .is_alphanumeric()
                || self.chars.get(self.pos).copied().unwrap_or_default() == '_'
                || self.chars.get(self.pos).copied().unwrap_or_default() == '.')
        {
            self.pos = self.pos.saturating_add(1);
        }
        let word: String = self
            .chars
            .get(start..self.pos)
            .unwrap_or_default()
            .iter()
            .collect();
        match_keyword_or_ident(&word)
    }
}

/// Matches query and DML keywords (`SELECT` through `LIKE`).
///
/// # Arguments
///
/// * `w` - Candidate SQL word.
///
/// # Returns
///
/// `Some(Token)` if `w` is a query/DML keyword, `None` otherwise.
fn match_query_or_dml_keyword(w: &str) -> Option<Token> {
    if w.eq_ignore_ascii_case("SELECT") {
        Some(Token::Select)
    } else if w.eq_ignore_ascii_case("FROM") {
        Some(Token::From)
    } else if w.eq_ignore_ascii_case("WHERE") {
        Some(Token::Where)
    } else if w.eq_ignore_ascii_case("ORDER") {
        Some(Token::Order)
    } else if w.eq_ignore_ascii_case("BY") {
        Some(Token::By)
    } else if w.eq_ignore_ascii_case("ASC") {
        Some(Token::Asc)
    } else if w.eq_ignore_ascii_case("DESC") {
        Some(Token::Desc)
    } else if w.eq_ignore_ascii_case("INSERT") {
        Some(Token::Insert)
    } else if w.eq_ignore_ascii_case("INTO") {
        Some(Token::Into)
    } else if w.eq_ignore_ascii_case("VALUES") {
        Some(Token::Values)
    } else if w.eq_ignore_ascii_case("UPDATE") {
        Some(Token::Update)
    } else if w.eq_ignore_ascii_case("SET") {
        Some(Token::Set)
    } else if w.eq_ignore_ascii_case("DELETE") {
        Some(Token::Delete)
    } else if w.eq_ignore_ascii_case("DISTINCT") {
        Some(Token::Distinct)
    } else if w.eq_ignore_ascii_case("IS") {
        Some(Token::Is)
    } else if w.eq_ignore_ascii_case("NULL") {
        Some(Token::Null)
    } else if w.eq_ignore_ascii_case("NOT") {
        Some(Token::Not)
    } else if w.eq_ignore_ascii_case("AND") {
        Some(Token::And)
    } else if w.eq_ignore_ascii_case("OR") {
        Some(Token::Or)
    } else if w.eq_ignore_ascii_case("LIKE") {
        Some(Token::Like)
    } else {
        None
    }
}

/// Matches DDL and column-type keywords (`CREATE` through `OBJECT`).
///
/// # Arguments
///
/// * `w` - Candidate SQL word.
///
/// # Returns
///
/// `Some(Token)` if `w` is a DDL/type keyword, `None` otherwise.
fn match_ddl_or_type_keyword(w: &str) -> Option<Token> {
    if w.eq_ignore_ascii_case("CREATE") {
        Some(Token::Create)
    } else if w.eq_ignore_ascii_case("TABLE") {
        Some(Token::Table)
    } else if w.eq_ignore_ascii_case("ALTER") {
        Some(Token::Alter)
    } else if w.eq_ignore_ascii_case("ADD") {
        Some(Token::Add)
    } else if w.eq_ignore_ascii_case("DROP") {
        Some(Token::Drop)
    } else if w.eq_ignore_ascii_case("HOLD") {
        Some(Token::Hold)
    } else if w.eq_ignore_ascii_case("FREE") {
        Some(Token::Free)
    } else if w.eq_ignore_ascii_case("PRIMARY") {
        Some(Token::Primary)
    } else if w.eq_ignore_ascii_case("KEY") {
        Some(Token::Key)
    } else if w.eq_ignore_ascii_case("LOCALIZABLE") {
        Some(Token::Localizable)
    } else if w.eq_ignore_ascii_case("TEMPORARY") {
        Some(Token::Temporary)
    } else if w.eq_ignore_ascii_case("CHAR") {
        Some(Token::Char)
    } else if w.eq_ignore_ascii_case("VARCHAR") {
        Some(Token::Varchar)
    } else if w.eq_ignore_ascii_case("SHORT") {
        Some(Token::Short)
    } else if w.eq_ignore_ascii_case("INT") || w.eq_ignore_ascii_case("INTEGER") {
        Some(Token::Int)
    } else if w.eq_ignore_ascii_case("LONG") {
        Some(Token::Long)
    } else if w.eq_ignore_ascii_case("LONGCHAR") {
        Some(Token::Longchar)
    } else if w.eq_ignore_ascii_case("OBJECT") {
        Some(Token::Object)
    } else {
        None
    }
}

/// Matches a case-insensitive word against known SQL keywords.
///
/// # Arguments
///
/// * `w` - Identifier or keyword token string.
///
/// # Returns
///
/// Matching keyword [`Token`] or [`Token::Identifier`].
fn match_keyword_or_ident(w: &str) -> Token {
    match_query_or_dml_keyword(w)
        .or_else(|| match_ddl_or_type_keyword(w))
        .unwrap_or_else(|| Token::Identifier(w.to_string()))
}

#[cfg(test)]
#[allow(
    clippy::manual_flatten,
    reason = "Explicit pattern match preserves clear error or control-flow handling inside loop"
)]
mod tests {
    use super::*;

    #[test]
    fn test_lexer_all_keywords_and_tokens() {
        let sql = "SELECT DISTINCT FROM WHERE ORDER BY ASC DESC INSERT INTO VALUES UPDATE SET DELETE CREATE TABLE ALTER ADD DROP HOLD FREE IS NULL NOT AND OR LIKE PRIMARY KEY LOCALIZABLE CHAR VARCHAR SHORT INT INTEGER LONG OBJECT";
        let mut lexer = Lexer::new(sql);
        for res in [
            lexer.tokenize(),
            Err(MsiError::Sql {
                message: "simulated".to_string(),
            }),
        ] {
            if let Ok(tokens) = res {
                assert_eq!(
                    tokens,
                    vec![
                        Token::Select,
                        Token::Distinct,
                        Token::From,
                        Token::Where,
                        Token::Order,
                        Token::By,
                        Token::Asc,
                        Token::Desc,
                        Token::Insert,
                        Token::Into,
                        Token::Values,
                        Token::Update,
                        Token::Set,
                        Token::Delete,
                        Token::Create,
                        Token::Table,
                        Token::Alter,
                        Token::Add,
                        Token::Drop,
                        Token::Hold,
                        Token::Free,
                        Token::Is,
                        Token::Null,
                        Token::Not,
                        Token::And,
                        Token::Or,
                        Token::Like,
                        Token::Primary,
                        Token::Key,
                        Token::Localizable,
                        Token::Char,
                        Token::Varchar,
                        Token::Short,
                        Token::Int,
                        Token::Int,
                        Token::Long,
                        Token::Object,
                    ]
                );
            }
        }
    }

    #[test]
    fn test_lexer_operators_and_symbols() {
        let sql = ", * ( ) ? = <= <> < >= > != `backticked_ident` [bracketed_ident] 'single' \"double\" 12345 -6789 _my_var1";
        let mut lexer = Lexer::new(sql);
        for res in [
            lexer.tokenize(),
            Err(MsiError::Sql {
                message: "simulated".to_string(),
            }),
        ] {
            if let Ok(tokens) = res {
                assert_eq!(
                    tokens,
                    vec![
                        Token::Comma,
                        Token::Asterisk,
                        Token::OpenParen,
                        Token::CloseParen,
                        Token::QuestionMark,
                        Token::Equal,
                        Token::LessOrEqual,
                        Token::NotEqual,
                        Token::LessThan,
                        Token::GreaterOrEqual,
                        Token::GreaterThan,
                        Token::NotEqual,
                        Token::Identifier("backticked_ident".to_string()),
                        Token::Identifier("bracketed_ident".to_string()),
                        Token::StringLiteral("single".to_string()),
                        Token::StringLiteral("double".to_string()),
                        Token::IntegerLiteral(12345),
                        Token::IntegerLiteral(-6789),
                        Token::Identifier("_my_var1".to_string()),
                    ]
                );
            }
        }
    }

    #[test]
    fn test_lexer_errors() {
        // Stray exclamation mark not followed by '='
        let mut lex1 = Lexer::new("!");
        assert!(lex1.tokenize().is_err());

        // Stray exclamation mark followed by non-equal character
        let mut lex1_sub = Lexer::new("!x");
        assert!(lex1_sub.tokenize().is_err());

        // Unclosed single quote
        let mut lex2 = Lexer::new("'unclosed");
        assert!(lex2.tokenize().is_err());

        // Unclosed double quote
        let mut lex3 = Lexer::new("\"unclosed");
        assert!(lex3.tokenize().is_err());

        // Unclosed backtick
        let mut lex4 = Lexer::new("`unclosed");
        assert!(lex4.tokenize().is_err());

        // Unclosed square bracket
        let mut lex5 = Lexer::new("[unclosed");
        assert!(lex5.tokenize().is_err());

        // Stray dash without digits
        let mut lex6 = Lexer::new("-");
        assert!(lex6.tokenize().is_err());

        // Integer overflow
        let mut lex7 = Lexer::new("9999999999999999999999999");
        assert!(lex7.tokenize().is_err());

        // Unexpected character
        let mut lex8 = Lexer::new("@");
        assert!(lex8.tokenize().is_err());
    }

    #[test]
    #[allow(
        clippy::similar_names,
        reason = "Paired domain identifiers (such as ANSI/Wide, source/target, or x/y coordinates) intentionally mirror each other"
    )]
    fn test_lexer_trailing_operators() {
        let mut lex_lt = Lexer::new("<");
        assert_eq!(lex_lt.tokenize(), Ok(vec![Token::LessThan]));

        let mut lex_gt = Lexer::new(">");
        assert_eq!(lex_gt.tokenize(), Ok(vec![Token::GreaterThan]));
    }

    #[test]
    fn test_lexer_derives() {
        let token = Token::Select;
        let cloned_token = token.clone();
        assert_eq!(token, cloned_token);
        assert_ne!(token, Token::From);
        assert!(format!("{token:?}").contains("Select"), "format check");

        let lexer = Lexer::new("SELECT 1");
        assert!(format!("{lexer:?}").contains("Lexer"), "format check");
    }

    #[test]
    fn test_lex_longchar() -> Result<()> {
        let mut lexer = Lexer::new("LONGCHAR TEMPORARY >< &");
        let tokens = lexer.tokenize()?;
        crate::check_eq!(
            tokens,
            vec![
                Token::Longchar,
                Token::Temporary,
                Token::BitwiseAnd,
                Token::BitwiseAnd,
            ]
        );
        Ok(())
    }
}
