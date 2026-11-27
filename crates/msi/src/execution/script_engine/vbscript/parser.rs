//! Recursive descent statement parser (`VbParser`) for `VBScript`.

use super::ast::{VbExpr, VbStmt};
use super::lexer::{VbToken, VbTokenKind};
use super::parser_expr::{parse_expression, parse_postfix};
use crate::error::{MsiError, Result};

/// Parser for `VBScript`.
pub(super) struct VbParser {
    /// Token stream.
    pub(super) tokens: Vec<VbToken>,
    /// Current position.
    pub(super) pos: usize,
}

impl VbParser {
    /// Creates a new [`VbParser`].
    ///
    /// # Arguments
    ///
    /// * `tokens` - Vector of lexical tokens.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    pub(super) const fn new(tokens: Vec<VbToken>) -> Self {
        Self { tokens, pos: 0 }
    }

    /// Peeks at current token.
    ///
    /// # Returns
    ///
    /// Reference to the current [`VbToken`], or a synthetic [`VbTokenKind::Eof`] token past the end.
    pub(super) fn peek(&self) -> &VbToken {
        self.tokens.get(self.pos).unwrap_or(&VbToken {
            kind: VbTokenKind::Eof,
            line: 0,
            col: 0,
        })
    }

    /// Advances and returns the current token.
    ///
    /// # Returns
    ///
    /// Cloned current [`VbToken`] prior to incrementing the cursor position.
    pub(super) fn advance(&mut self) -> VbToken {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos = self.pos.saturating_add(1);
        }
        tok
    }

    /// Checks and consumes token kind if matching.
    ///
    /// # Arguments
    ///
    /// * `kind` - Expected [`VbTokenKind`].
    ///
    /// # Returns
    ///
    /// `true` if the current token matched `kind` and was consumed; `false` otherwise.
    pub(super) fn match_token(&mut self, kind: &VbTokenKind) -> bool {
        if &self.peek().kind == kind {
            self.advance();
            true
        } else {
            false
        }
    }

    /// Skips newline and colon statement separators.
    fn skip_newlines(&mut self) {
        while self.peek().kind == VbTokenKind::Newline || self.peek().kind == VbTokenKind::Colon {
            self.advance();
        }
    }

    /// Expects specific token kind or returns parse error.
    ///
    /// # Arguments
    ///
    /// * `kind` - Expected [`VbTokenKind`].
    /// * `msg` - Expected construct description.
    ///
    /// # Returns
    ///
    /// Consumed [`VbToken`] matching `kind`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on mismatch.
    pub(super) fn expect(&mut self, kind: &VbTokenKind, msg: &str) -> Result<VbToken> {
        let tok = self.peek().clone();
        if &tok.kind == kind {
            Ok(self.advance())
        } else {
            Err(MsiError::ScriptRuntimeError {
                line: tok.line,
                col: tok.col,
                message: format!("VBScript parse error: expected {msg}, found {:?}", tok.kind),
            })
        }
    }

    /// Parses the entire program into statements.
    ///
    /// # Returns
    ///
    /// Collected [`VbStmt`] AST nodes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on syntax errors.
    pub(super) fn parse_program(&mut self) -> Result<Vec<VbStmt>> {
        let mut stmts = Vec::new();
        self.skip_newlines();
        while self.peek().kind != VbTokenKind::Eof {
            stmts.push(self.parse_statement()?);
            self.skip_newlines();
        }
        Ok(stmts)
    }

    /// Parses a single statement.
    ///
    /// # Returns
    ///
    /// Parsed [`VbStmt`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed statement syntax.
    fn parse_statement(&mut self) -> Result<VbStmt> {
        self.skip_newlines();
        let tok = self.peek().clone();
        match tok.kind {
            VbTokenKind::KeywordDim => self.parse_dim_stmt(&tok),
            VbTokenKind::KeywordOn => self.parse_on_error_stmt(&tok),
            VbTokenKind::KeywordSub => self.parse_routine_decl(&tok, false),
            VbTokenKind::KeywordFunction => self.parse_routine_decl(&tok, true),
            VbTokenKind::KeywordIf => self.parse_if_stmt(&tok),
            VbTokenKind::KeywordWhile => self.parse_while_stmt(&tok),
            VbTokenKind::KeywordFor => self.parse_for_stmt(&tok),
            VbTokenKind::KeywordExit => self.parse_exit_stmt(&tok),
            VbTokenKind::KeywordCall => {
                self.advance();
                Ok(VbStmt::Call(parse_expression(self)?))
            }
            VbTokenKind::KeywordSet => {
                self.advance();
                let target = parse_postfix(self)?;
                self.expect(&VbTokenKind::Equal, "'=' in Set statement")?;
                let value = parse_expression(self)?;
                Ok(VbStmt::Assign {
                    target,
                    value,
                    line: tok.line,
                    col: tok.col,
                })
            }
            _ => self.parse_assign_or_implicit_call(&tok),
        }
    }

    /// Parses `Dim a, b, ...`.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `Dim` [`VbToken`].
    ///
    /// # Returns
    ///
    /// [`VbStmt::Dim`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if variable identifier is missing.
    fn parse_dim_stmt(&mut self, tok: &VbToken) -> Result<VbStmt> {
        self.advance();
        let mut vars = Vec::new();
        loop {
            let next_tok = self.advance();
            let VbTokenKind::Identifier(id) = next_tok.kind else {
                return Err(MsiError::ScriptRuntimeError {
                    line: next_tok.line,
                    col: next_tok.col,
                    message: "Expected variable name after Dim".to_string(),
                });
            };
            vars.push(id);
            if !self.match_token(&VbTokenKind::Comma) {
                break;
            }
        }
        Ok(VbStmt::Dim(vars, tok.line, tok.col))
    }

    /// Parses `On Error Resume Next` or `On Error Goto 0`.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `On` [`VbToken`].
    ///
    /// # Returns
    ///
    /// [`VbStmt::OnErrorResumeNext`] or [`VbStmt::OnErrorGotoZero`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on unsupported `On Error` syntax.
    fn parse_on_error_stmt(&mut self, tok: &VbToken) -> Result<VbStmt> {
        self.advance();
        self.expect(&VbTokenKind::KeywordError, "'Error' after 'On'")?;
        if self.match_token(&VbTokenKind::KeywordResume) {
            if self.match_token(&VbTokenKind::KeywordNext) {
                return Ok(VbStmt::OnErrorResumeNext {
                    line: tok.line,
                    col: tok.col,
                });
            }
        } else if self.match_token(&VbTokenKind::KeywordGoto) {
            let zero_tok = self.advance();
            if zero_tok.kind == VbTokenKind::Integer(0) {
                return Ok(VbStmt::OnErrorGotoZero {
                    line: tok.line,
                    col: tok.col,
                });
            }
        }
        Err(MsiError::ScriptRuntimeError {
            line: tok.line,
            col: tok.col,
            message: "Unsupported 'On Error' directive".to_string(),
        })
    }

    /// Parses `Sub Name(...) ... End Sub` or `Function Name(...) ... End Function`.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `Sub` or `Function` [`VbToken`].
    /// * `is_function` - `true` for `Function`, `false` for `Sub`.
    ///
    /// # Returns
    ///
    /// [`VbStmt::SubDecl`] or [`VbStmt::FunctionDecl`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on missing name, parameters, or closing `End`.
    fn parse_routine_decl(&mut self, tok: &VbToken, is_function: bool) -> Result<VbStmt> {
        self.advance();
        let next_tok = self.advance();
        let label = if is_function {
            "function"
        } else {
            "subroutine"
        };
        let name = match next_tok.kind {
            VbTokenKind::Identifier(s) => s,
            other => {
                return Err(MsiError::ScriptRuntimeError {
                    line: next_tok.line,
                    col: next_tok.col,
                    message: format!("Expected {label} name, found {other:?}"),
                });
            }
        };
        let parameters = self.parse_parameter_list()?;
        self.skip_newlines();
        let mut body = Vec::new();
        while !(if is_function {
            self.is_end_function()
        } else {
            self.is_end_sub()
        }) && self.peek().kind != VbTokenKind::Eof
        {
            body.push(self.parse_statement()?);
            self.skip_newlines();
        }
        self.expect(&VbTokenKind::KeywordEnd, "'End'")?;
        self.advance();
        if is_function {
            Ok(VbStmt::FunctionDecl {
                name,
                parameters,
                body,
                line: tok.line,
                col: tok.col,
            })
        } else {
            Ok(VbStmt::SubDecl {
                name,
                parameters,
                body,
                line: tok.line,
                col: tok.col,
            })
        }
    }

    /// Parses `If ... Then ... [ElseIf ... Then ...] [Else ...] End If`.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `If` [`VbToken`].
    ///
    /// # Returns
    ///
    /// [`VbStmt::If`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on missing `Then`, malformed clauses, or missing `End If`.
    fn parse_if_stmt(&mut self, tok: &VbToken) -> Result<VbStmt> {
        self.advance();
        let condition = parse_expression(self)?;
        self.expect(&VbTokenKind::KeywordThen, "'Then' after 'If' condition")?;
        self.skip_newlines();

        let mut then_branch = Vec::new();
        while !self.is_if_boundary() && self.peek().kind != VbTokenKind::Eof {
            then_branch.push(self.parse_statement()?);
            self.skip_newlines();
        }

        let mut elseif_branches = Vec::new();
        while self.match_token(&VbTokenKind::KeywordElseIf) {
            let elif_cond = parse_expression(self)?;
            self.expect(&VbTokenKind::KeywordThen, "'Then' after 'ElseIf'")?;
            self.skip_newlines();
            let mut elif_body = Vec::new();
            while !self.is_if_boundary() && self.peek().kind != VbTokenKind::Eof {
                elif_body.push(self.parse_statement()?);
                self.skip_newlines();
            }
            elseif_branches.push((elif_cond, elif_body));
        }

        let else_branch = if self.match_token(&VbTokenKind::KeywordElse) {
            self.skip_newlines();
            let mut else_body = Vec::new();
            while !self.is_end_if() && self.peek().kind != VbTokenKind::Eof {
                else_body.push(self.parse_statement()?);
                self.skip_newlines();
            }
            Some(else_body)
        } else {
            None
        };

        self.expect(&VbTokenKind::KeywordEnd, "'End'")?;
        self.advance();
        Ok(VbStmt::If {
            condition,
            then_branch,
            elseif_branches,
            else_branch,
            line: tok.line,
            col: tok.col,
        })
    }

    /// Parses `While ... Wend`.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `While` [`VbToken`].
    ///
    /// # Returns
    ///
    /// [`VbStmt::While`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed condition/body or missing `Wend`.
    fn parse_while_stmt(&mut self, tok: &VbToken) -> Result<VbStmt> {
        self.advance();
        let condition = parse_expression(self)?;
        self.skip_newlines();
        let mut body = Vec::new();
        while self.peek().kind != VbTokenKind::KeywordWend && self.peek().kind != VbTokenKind::Eof {
            body.push(self.parse_statement()?);
            self.skip_newlines();
        }
        self.expect(&VbTokenKind::KeywordWend, "'Wend' ending 'While' loop")?;
        Ok(VbStmt::While {
            condition,
            body,
            line: tok.line,
            col: tok.col,
        })
    }

    /// Parses `For var = start To end [Step step] ... Next [var]`.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `For` [`VbToken`].
    ///
    /// # Returns
    ///
    /// [`VbStmt::For`] AST node.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on missing variable, `=`, `To`, or `Next`.
    fn parse_for_stmt(&mut self, tok: &VbToken) -> Result<VbStmt> {
        self.advance();
        let next_tok = self.advance();
        let var_name = match next_tok.kind {
            VbTokenKind::Identifier(s) => s,
            other => {
                return Err(MsiError::ScriptRuntimeError {
                    line: next_tok.line,
                    col: next_tok.col,
                    message: format!("Expected for loop variable, found {other:?}"),
                });
            }
        };
        self.expect(&VbTokenKind::Equal, "'=' in For loop")?;
        let start = parse_expression(self)?;
        self.expect(&VbTokenKind::KeywordTo, "'To' in For loop")?;
        let end = parse_expression(self)?;
        let step = self
            .match_token(&VbTokenKind::KeywordStep)
            .then(|| parse_expression(self))
            .transpose()?;
        self.skip_newlines();
        let mut body = Vec::new();
        while self.peek().kind != VbTokenKind::KeywordNext && self.peek().kind != VbTokenKind::Eof {
            body.push(self.parse_statement()?);
            self.skip_newlines();
        }
        self.expect(&VbTokenKind::KeywordNext, "'Next' ending 'For' loop")?;
        if matches!(self.peek().kind, VbTokenKind::Identifier(_)) {
            self.advance();
        }
        Ok(VbStmt::For {
            var_name,
            start,
            end,
            step,
            body,
            line: tok.line,
            col: tok.col,
        })
    }

    /// Parses `Exit Sub` or `Exit Function`.
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading `Exit` [`VbToken`].
    ///
    /// # Returns
    ///
    /// [`VbStmt::ExitSub`] or [`VbStmt::ExitFunction`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on unsupported `Exit` target.
    fn parse_exit_stmt(&mut self, tok: &VbToken) -> Result<VbStmt> {
        self.advance();
        if self.match_token(&VbTokenKind::KeywordSub) {
            Ok(VbStmt::ExitSub)
        } else if self.match_token(&VbTokenKind::KeywordFunction) {
            Ok(VbStmt::ExitFunction)
        } else {
            Err(MsiError::ScriptRuntimeError {
                line: tok.line,
                col: tok.col,
                message: "Unsupported 'Exit' statement in VBScript".to_string(),
            })
        }
    }

    /// Parses an assignment (`lhs = rhs`) or bare subroutine invocation (`MySub arg1, arg2`).
    ///
    /// # Arguments
    ///
    /// * `tok` - Leading statement [`VbToken`].
    ///
    /// # Returns
    ///
    /// [`VbStmt::Assign`] or [`VbStmt::Call`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on malformed target or argument expressions.
    fn parse_assign_or_implicit_call(&mut self, tok: &VbToken) -> Result<VbStmt> {
        let expr = parse_postfix(self)?;
        if self.match_token(&VbTokenKind::Equal) {
            let value = parse_expression(self)?;
            return Ok(VbStmt::Assign {
                target: expr,
                value,
                line: tok.line,
                col: tok.col,
            });
        }
        let mut args = Vec::new();
        if !matches!(
            self.peek().kind,
            VbTokenKind::Newline | VbTokenKind::Colon | VbTokenKind::Eof
        ) {
            loop {
                args.push(parse_expression(self)?);
                if !self.match_token(&VbTokenKind::Comma) {
                    break;
                }
            }
        }
        if args.is_empty() {
            Ok(VbStmt::Call(expr))
        } else {
            Ok(VbStmt::Call(VbExpr::Call {
                callee: Box::new(expr),
                arguments: args,
                line: tok.line,
                col: tok.col,
            }))
        }
    }

    /// Parses parameter list for `Sub` or `Function`.
    ///
    /// # Returns
    ///
    /// Parameter identifier list.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if `)` is missing.
    fn parse_parameter_list(&mut self) -> Result<Vec<String>> {
        let mut params = Vec::new();
        if self.match_token(&VbTokenKind::LeftParen) {
            if self.peek().kind != VbTokenKind::RightParen {
                loop {
                    let next_tok = self.advance();
                    if let VbTokenKind::Identifier(id) = next_tok.kind {
                        params.push(id);
                    }
                    if !self.match_token(&VbTokenKind::Comma) {
                        break;
                    }
                }
            }
            self.expect(&VbTokenKind::RightParen, "')' closing parameter list")?;
        }
        Ok(params)
    }

    /// Checks if current token sequence is `End Sub`.
    ///
    /// # Returns
    ///
    /// `true` if the current and next tokens form `End Sub`.
    pub(super) fn is_end_sub(&self) -> bool {
        self.peek().kind == VbTokenKind::KeywordEnd
            && self
                .tokens
                .get(self.pos.saturating_add(1))
                .is_some_and(|next| next.kind == VbTokenKind::KeywordSub)
    }

    /// Checks if current token sequence is `End Function`.
    ///
    /// # Returns
    ///
    /// `true` if the current and next tokens form `End Function`.
    pub(super) fn is_end_function(&self) -> bool {
        self.peek().kind == VbTokenKind::KeywordEnd
            && self
                .tokens
                .get(self.pos.saturating_add(1))
                .is_some_and(|next| next.kind == VbTokenKind::KeywordFunction)
    }

    /// Checks whether an `If` block boundary (`ElseIf`, `Else`, `End If`) is reached.
    ///
    /// # Returns
    ///
    /// `true` if at `ElseIf`, `Else`, or `End If`.
    fn is_if_boundary(&self) -> bool {
        matches!(
            self.peek().kind,
            VbTokenKind::KeywordElseIf | VbTokenKind::KeywordElse
        ) || self.is_end_if()
    }

    /// Checks whether current token sequence is `End If`.
    ///
    /// # Returns
    ///
    /// `true` if the current and next tokens form `End If`.
    pub(super) fn is_end_if(&self) -> bool {
        self.peek().kind == VbTokenKind::KeywordEnd
            && self
                .tokens
                .get(self.pos.saturating_add(1))
                .is_some_and(|next| next.kind == VbTokenKind::KeywordIf)
    }
}
