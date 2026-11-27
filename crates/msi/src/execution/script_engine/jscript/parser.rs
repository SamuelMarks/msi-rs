//! Recursive descent parser (`Parser`) translating `JScript` tokens into AST statements and expressions.

use super::ast::{BinaryOp, Expr, JsValue, Stmt, UnaryOp};
use super::lexer::{Token, TokenKind};
use crate::error::{MsiError, Result};

/// Recursive descent parser for `JScript` programs.
pub(super) struct Parser {
    /// Input tokens.
    tokens: Vec<Token>,
    /// Current token position.
    pos: usize,
}

impl Parser {
    /// Creates a new [`Parser`].
    ///
    /// # Arguments
    ///
    /// * `tokens` - Vector of lexical tokens.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    pub(super) const fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    /// Peeks at current token without advancing.
    ///
    /// # Returns
    ///
    /// Reference to the current [`Token`], or a synthetic [`TokenKind::Eof`] token past the end.
    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token {
            kind: TokenKind::Eof,
            line: 0,
            col: 0,
        })
    }

    /// Advances and returns the current token.
    ///
    /// # Returns
    ///
    /// Cloned current [`Token`] prior to incrementing the cursor position.
    pub(super) fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos = self.pos.saturating_add(1);
        }
        tok
    }

    /// Matches and consumes the expected token kind if present.
    ///
    /// # Arguments
    ///
    /// * `kind` - Expected [`TokenKind`].
    ///
    /// # Returns
    ///
    /// `true` if the current token matched `kind` and was consumed; `false` otherwise.
    fn match_token(&mut self, kind: &TokenKind) -> bool {
        if &self.peek().kind == kind {
            self.advance();
            true
        } else {
            false
        }
    }

    /// Expects a specific token kind or returns a descriptive parse error.
    ///
    /// # Arguments
    ///
    /// * `kind` - Expected [`TokenKind`].
    /// * `msg` - Human-readable token description for diagnostics.
    ///
    /// # Returns
    ///
    /// Consumed [`Token`] matching `kind`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on mismatch.
    fn expect(&mut self, kind: &TokenKind, msg: &str) -> Result<Token> {
        let tok = self.peek().clone();
        if &tok.kind == kind {
            Ok(self.advance())
        } else {
            Err(MsiError::ScriptRuntimeError {
                line: tok.line,
                col: tok.col,
                message: format!("Parse error: expected {msg}, found {:?}", tok.kind),
            })
        }
    }

    /// Parses the entire token stream as a list of statements.
    ///
    /// # Returns
    ///
    /// Vector of parsed [`Stmt`] nodes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if any statement fails to parse.
    pub(super) fn parse_program(&mut self) -> Result<Vec<Stmt>> {
        let mut statements = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            statements.push(self.parse_statement()?);
        }
        Ok(statements)
    }

    /// Parses a single statement.
    ///
    /// # Returns
    ///
    /// Parsed [`Stmt`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on invalid statement syntax.
    fn parse_statement(&mut self) -> Result<Stmt> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::KeywordVar | TokenKind::KeywordLet => self.parse_var_decl(&tok),
            TokenKind::KeywordIf => self.parse_if_stmt(&tok),
            TokenKind::KeywordWhile => self.parse_while_stmt(&tok),
            TokenKind::KeywordFor => self.parse_for_stmt(&tok),
            TokenKind::KeywordFunction => self.parse_function_decl(&tok),
            TokenKind::KeywordReturn => self.parse_return_stmt(&tok),
            TokenKind::LeftBrace => self.parse_block_stmt(),
            _ => {
                let expr = self.parse_expression()?;
                let _semi = self.match_token(&TokenKind::Semicolon);
                Ok(Stmt::Expr(expr))
            }
        }
    }

    /// Parses a `var` or `let` variable declaration statement.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `var`/`let` keyword [`Token`].
    ///
    /// # Returns
    ///
    /// [`Stmt::VarDecl`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if identifier or initializer expression is malformed.
    fn parse_var_decl(&mut self, tok: &Token) -> Result<Stmt> {
        self.advance();
        let next_tok = self.advance();
        let name = match next_tok.kind {
            TokenKind::Identifier(s) => s,
            other => {
                return Err(MsiError::ScriptRuntimeError {
                    line: next_tok.line,
                    col: next_tok.col,
                    message: format!("Expected variable identifier, found {other:?}"),
                });
            }
        };
        let init = self
            .match_token(&TokenKind::Equal)
            .then(|| self.parse_expression())
            .transpose()?;
        let _semi = self.match_token(&TokenKind::Semicolon);
        Ok(Stmt::VarDecl {
            name,
            init,
            line: tok.line,
            col: tok.col,
        })
    }

    /// Parses an `if (...) ... [else ...]` statement.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `if` keyword [`Token`].
    ///
    /// # Returns
    ///
    /// [`Stmt::If`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on missing parentheses or malformed branches.
    fn parse_if_stmt(&mut self, tok: &Token) -> Result<Stmt> {
        self.advance();
        self.expect(&TokenKind::LeftParen, "'(' after 'if'")?;
        let condition = self.parse_expression()?;
        self.expect(&TokenKind::RightParen, "')' after if condition")?;
        let then_branch = Box::new(self.parse_statement()?);
        let else_branch = self
            .match_token(&TokenKind::KeywordElse)
            .then(|| self.parse_statement().map(Box::new))
            .transpose()?;
        Ok(Stmt::If {
            condition,
            then_branch,
            else_branch,
            line: tok.line,
            col: tok.col,
        })
    }

    /// Parses a `while (...) ...` statement.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `while` keyword [`Token`].
    ///
    /// # Returns
    ///
    /// [`Stmt::While`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on missing parentheses or malformed body.
    fn parse_while_stmt(&mut self, tok: &Token) -> Result<Stmt> {
        self.advance();
        self.expect(&TokenKind::LeftParen, "'(' after 'while'")?;
        let condition = self.parse_expression()?;
        self.expect(&TokenKind::RightParen, "')' after while condition")?;
        let body = Box::new(self.parse_statement()?);
        Ok(Stmt::While {
            condition,
            body,
            line: tok.line,
            col: tok.col,
        })
    }

    /// Parses a `for (init; cond; step) body` statement.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `for` keyword [`Token`].
    ///
    /// # Returns
    ///
    /// [`Stmt::For`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed clauses or missing delimiters.
    fn parse_for_stmt(&mut self, tok: &Token) -> Result<Stmt> {
        self.advance();
        self.expect(&TokenKind::LeftParen, "'(' after 'for'")?;
        let init = if self.match_token(&TokenKind::Semicolon) {
            None
        } else {
            Some(Box::new(self.parse_statement()?))
        };
        let condition = if self.peek().kind == TokenKind::Semicolon {
            None
        } else {
            Some(self.parse_expression()?)
        };
        self.expect(&TokenKind::Semicolon, "';' in for loop")?;
        let step = if self.peek().kind == TokenKind::RightParen {
            None
        } else {
            Some(self.parse_expression()?)
        };
        self.expect(&TokenKind::RightParen, "')' after for clauses")?;
        let body = Box::new(self.parse_statement()?);
        Ok(Stmt::For {
            init,
            condition,
            step,
            body,
            line: tok.line,
            col: tok.col,
        })
    }

    /// Parses a `function name(params...) { ... }` declaration.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `function` keyword [`Token`].
    ///
    /// # Returns
    ///
    /// [`Stmt::FunctionDecl`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on missing name, parameter list, or body braces.
    fn parse_function_decl(&mut self, tok: &Token) -> Result<Stmt> {
        self.advance();
        let next_tok = self.advance();
        let name = match next_tok.kind {
            TokenKind::Identifier(s) => s,
            other => {
                return Err(MsiError::ScriptRuntimeError {
                    line: next_tok.line,
                    col: next_tok.col,
                    message: format!("Expected function name, found {other:?}"),
                });
            }
        };
        self.expect(&TokenKind::LeftParen, "'(' after function name")?;
        let mut parameters = Vec::new();
        if self.peek().kind != TokenKind::RightParen {
            loop {
                let param_tok = self.advance();
                if let TokenKind::Identifier(p) = param_tok.kind {
                    parameters.push(p);
                }
                if !self.match_token(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RightParen, "')' after function parameters")?;
        self.expect(&TokenKind::LeftBrace, "'{' at function body start")?;
        let mut body = Vec::new();
        while self.peek().kind != TokenKind::RightBrace && self.peek().kind != TokenKind::Eof {
            body.push(self.parse_statement()?);
        }
        self.expect(&TokenKind::RightBrace, "'}' at function body end")?;
        Ok(Stmt::FunctionDecl {
            name,
            parameters,
            body,
            line: tok.line,
            col: tok.col,
        })
    }

    /// Parses a `return [expr];` statement.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `return` keyword [`Token`].
    ///
    /// # Returns
    ///
    /// [`Stmt::Return`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if return expression fails to parse.
    fn parse_return_stmt(&mut self, tok: &Token) -> Result<Stmt> {
        self.advance();
        let value = if self.peek().kind == TokenKind::Semicolon {
            None
        } else {
            Some(self.parse_expression()?)
        };
        let _semi = self.match_token(&TokenKind::Semicolon);
        Ok(Stmt::Return {
            value,
            line: tok.line,
            col: tok.col,
        })
    }

    /// Parses a `{ ... }` block statement.
    ///
    /// # Returns
    ///
    /// [`Stmt::Block`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if closing `}` is missing or inner statements fail.
    fn parse_block_stmt(&mut self) -> Result<Stmt> {
        self.advance();
        let mut block_stmts = Vec::new();
        while self.peek().kind != TokenKind::RightBrace && self.peek().kind != TokenKind::Eof {
            block_stmts.push(self.parse_statement()?);
        }
        self.expect(&TokenKind::RightBrace, "'}' at block end")?;
        Ok(Stmt::Block(block_stmts))
    }

    /// Parses an expression.
    ///
    /// # Returns
    ///
    /// Parsed top-level [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed expression syntax.
    fn parse_expression(&mut self) -> Result<Expr> {
        self.parse_assignment()
    }

    /// Parses an assignment expression (`=`, `+=`, `-=`).
    ///
    /// # Returns
    ///
    /// Parsed assignment or higher-precedence [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if RHS fails to parse.
    fn parse_assignment(&mut self) -> Result<Expr> {
        let expr = self.parse_ternary()?;
        if self.match_token(&TokenKind::Equal) {
            let val = self.parse_assignment()?;
            return Ok(Expr::Assign {
                target: Box::new(expr),
                value: Box::new(val),
                line: self.peek().line,
                col: self.peek().col,
            });
        }
        for (tok_kind, op) in [
            (TokenKind::PlusEqual, BinaryOp::Add),
            (TokenKind::MinusEqual, BinaryOp::Subtract),
        ] {
            if self.match_token(&tok_kind) {
                let val = self.parse_assignment()?;
                let line = self.peek().line;
                let col = self.peek().col;
                let compound = Expr::Binary {
                    op,
                    left: Box::new(expr.clone()),
                    right: Box::new(val),
                    line,
                    col,
                };
                return Ok(Expr::Assign {
                    target: Box::new(expr),
                    value: Box::new(compound),
                    line,
                    col,
                });
            }
        }
        Ok(expr)
    }

    /// Parses ternary conditional operator `? :`.
    ///
    /// # Returns
    ///
    /// Parsed ternary conditional or higher-precedence [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if `:` or branch expressions are malformed.
    fn parse_ternary(&mut self) -> Result<Expr> {
        let mut expr = self.parse_logical_or()?;
        if self.match_token(&TokenKind::Question) {
            let true_expr = self.parse_expression()?;
            self.expect(&TokenKind::Colon, "':' in ternary conditional")?;
            let false_expr = self.parse_expression()?;
            expr = Expr::Ternary {
                condition: Box::new(expr),
                true_expr: Box::new(true_expr),
                false_expr: Box::new(false_expr),
                line: self.peek().line,
                col: self.peek().col,
            };
        }
        Ok(expr)
    }

    /// Parses logical OR `||`.
    ///
    /// # Returns
    ///
    /// Parsed logical OR or higher-precedence [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
    fn parse_logical_or(&mut self) -> Result<Expr> {
        let mut left = self.parse_logical_and()?;
        while self.match_token(&TokenKind::PipePipe) {
            let right = self.parse_logical_and()?;
            left = Expr::Binary {
                op: BinaryOp::Or,
                left: Box::new(left),
                right: Box::new(right),
                line: self.peek().line,
                col: self.peek().col,
            };
        }
        Ok(left)
    }

    /// Parses logical AND `&&`.
    ///
    /// # Returns
    ///
    /// Parsed logical AND or higher-precedence [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
    fn parse_logical_and(&mut self) -> Result<Expr> {
        let mut left = self.parse_equality()?;
        while self.match_token(&TokenKind::AmpAmp) {
            let right = self.parse_equality()?;
            left = Expr::Binary {
                op: BinaryOp::And,
                left: Box::new(left),
                right: Box::new(right),
                line: self.peek().line,
                col: self.peek().col,
            };
        }
        Ok(left)
    }

    /// Parses a left-associative binary operator level given a token-to-operator mapper and next-precedence parser.
    ///
    /// # Arguments
    ///
    /// * `map_op` - Maps [`TokenKind`] to `Some(BinaryOp)` when at this precedence level.
    /// * `next_level` - Parser function for the next tighter precedence level.
    ///
    /// # Returns
    ///
    /// Left-associated [`Expr`] AST subtree.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if any operand fails to parse.
    fn parse_binary_chain(
        &mut self,
        map_op: fn(&TokenKind) -> Option<BinaryOp>,
        next_level: fn(&mut Self) -> Result<Expr>,
    ) -> Result<Expr> {
        let mut left = next_level(self)?;
        loop {
            let tok = self.peek().clone();
            let Some(op) = map_op(&tok.kind) else {
                break;
            };
            self.advance();
            let right = next_level(self)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                line: tok.line,
                col: tok.col,
            };
        }
        Ok(left)
    }

    /// Parses equality operators `==`, `!=`, `===`, `!==`.
    ///
    /// # Returns
    ///
    /// Parsed equality or relational [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
    fn parse_equality(&mut self) -> Result<Expr> {
        self.parse_binary_chain(
            |k| match k {
                TokenKind::EqualEqual => Some(BinaryOp::Equal),
                TokenKind::NotEqual => Some(BinaryOp::NotEqual),
                TokenKind::EqualEqualEqual => Some(BinaryOp::StrictEqual),
                TokenKind::NotEqualEqual => Some(BinaryOp::StrictNotEqual),
                _ => None,
            },
            Self::parse_comparison,
        )
    }

    /// Parses relational comparison operators `<`, `<=`, `>`, `>=`.
    ///
    /// # Returns
    ///
    /// Parsed relational comparison or additive [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
    fn parse_comparison(&mut self) -> Result<Expr> {
        self.parse_binary_chain(
            |k| match k {
                TokenKind::Less => Some(BinaryOp::Less),
                TokenKind::LessEqual => Some(BinaryOp::LessEqual),
                TokenKind::Greater => Some(BinaryOp::Greater),
                TokenKind::GreaterEqual => Some(BinaryOp::GreaterEqual),
                _ => None,
            },
            Self::parse_addition,
        )
    }

    /// Parses addition and subtraction `+`, `-`.
    ///
    /// # Returns
    ///
    /// Parsed additive or multiplicative [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
    fn parse_addition(&mut self) -> Result<Expr> {
        self.parse_binary_chain(
            |k| match k {
                TokenKind::Plus => Some(BinaryOp::Add),
                TokenKind::Minus => Some(BinaryOp::Subtract),
                _ => None,
            },
            Self::parse_multiplication,
        )
    }

    /// Parses multiplication, division, modulo `*`, `/`, `%`.
    ///
    /// # Returns
    ///
    /// Parsed multiplicative or unary [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
    fn parse_multiplication(&mut self) -> Result<Expr> {
        self.parse_binary_chain(
            |k| match k {
                TokenKind::Star => Some(BinaryOp::Multiply),
                TokenKind::Slash => Some(BinaryOp::Divide),
                TokenKind::Percent => Some(BinaryOp::Modulo),
                _ => None,
            },
            Self::parse_unary,
        )
    }

    /// Parses unary prefix operators `-`, `!`, `++`, `--`.
    ///
    /// # Returns
    ///
    /// Parsed prefix unary or postfix [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed operand.
    fn parse_unary(&mut self) -> Result<Expr> {
        let tok = self.peek().clone();
        let op = match tok.kind {
            TokenKind::Minus => Some(UnaryOp::Negate),
            TokenKind::Bang => Some(UnaryOp::Not),
            TokenKind::PlusPlus => Some(UnaryOp::PreIncrement),
            TokenKind::MinusMinus => Some(UnaryOp::PreDecrement),
            _ => None,
        };
        if let Some(unary_op) = op {
            self.advance();
            let expr = self.parse_unary()?;
            Ok(Expr::Unary {
                op: unary_op,
                expr: Box::new(expr),
                line: tok.line,
                col: tok.col,
            })
        } else {
            self.parse_postfix()
        }
    }

    /// Parses postfix operations (calls, index access, member access, `++`, `--`).
    ///
    /// # Returns
    ///
    /// Parsed postfix [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed member/index/call syntax.
    fn parse_postfix(&mut self) -> Result<Expr> {
        let mut expr = self.parse_primary()?;
        loop {
            let tok = self.peek().clone();
            match tok.kind {
                TokenKind::Dot => {
                    self.advance();
                    let prop_tok = self.advance();
                    let prop = match prop_tok.kind {
                        TokenKind::Identifier(s) => s,
                        other => {
                            return Err(MsiError::ScriptRuntimeError {
                                line: prop_tok.line,
                                col: prop_tok.col,
                                message: format!("Expected member name after '.', found {other:?}"),
                            });
                        }
                    };
                    expr = Expr::MemberAccess {
                        object: Box::new(expr),
                        property: prop,
                        line: tok.line,
                        col: tok.col,
                    };
                }
                TokenKind::LeftBracket => {
                    self.advance();
                    let index = self.parse_expression()?;
                    self.expect(&TokenKind::RightBracket, "']' after index expression")?;
                    expr = Expr::IndexAccess {
                        object: Box::new(expr),
                        index: Box::new(index),
                        line: tok.line,
                        col: tok.col,
                    };
                }
                TokenKind::LeftParen => {
                    self.advance();
                    let mut arguments = Vec::new();
                    if self.peek().kind != TokenKind::RightParen {
                        loop {
                            arguments.push(self.parse_expression()?);
                            if !self.match_token(&TokenKind::Comma) {
                                break;
                            }
                        }
                    }
                    self.expect(&TokenKind::RightParen, "')' after call arguments")?;
                    expr = Expr::Call {
                        callee: Box::new(expr),
                        arguments,
                        line: tok.line,
                        col: tok.col,
                    };
                }
                TokenKind::PlusPlus => {
                    self.advance();
                    expr = Expr::Unary {
                        op: UnaryOp::PostIncrement,
                        expr: Box::new(expr),
                        line: tok.line,
                        col: tok.col,
                    };
                }
                TokenKind::MinusMinus => {
                    self.advance();
                    expr = Expr::Unary {
                        op: UnaryOp::PostDecrement,
                        expr: Box::new(expr),
                        line: tok.line,
                        col: tok.col,
                    };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    /// Parses primary tokens (literals, identifiers, parentheses).
    ///
    /// # Returns
    ///
    /// Parsed literal, identifier, or parenthesized [`Expr`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on unexpected token.
    fn parse_primary(&mut self) -> Result<Expr> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::Number(n) => Ok(Expr::Literal(JsValue::Number(n), tok.line, tok.col)),
            TokenKind::StringLiteral(s) => Ok(Expr::Literal(JsValue::String(s), tok.line, tok.col)),
            TokenKind::KeywordTrue => Ok(Expr::Literal(JsValue::Boolean(true), tok.line, tok.col)),
            TokenKind::KeywordFalse => {
                Ok(Expr::Literal(JsValue::Boolean(false), tok.line, tok.col))
            }
            TokenKind::KeywordNull => Ok(Expr::Literal(JsValue::Null, tok.line, tok.col)),
            TokenKind::KeywordUndefined => Ok(Expr::Literal(JsValue::Undefined, tok.line, tok.col)),
            TokenKind::Identifier(id) => Ok(Expr::Identifier(id, tok.line, tok.col)),
            TokenKind::LeftParen => {
                let expr = self.parse_expression()?;
                self.expect(&TokenKind::RightParen, "')' closing parenthesis")?;
                Ok(expr)
            }
            _ => Err(MsiError::ScriptRuntimeError {
                line: tok.line,
                col: tok.col,
                message: format!("Unexpected token in expression: {:?}", tok.kind),
            }),
        }
    }
}
