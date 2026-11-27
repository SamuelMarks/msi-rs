//! `VBScript` AST interpreter (`VBScriptEngine`), `VbErr`, subroutine scopes, and expression evaluator.

use super::ast::{Variant, VbBinaryOp, VbExpr, VbStmt, VbUnaryOp};
use super::builtins::{call_function, call_method};
use super::lexer::VbLexer;
use super::parser::VbParser;
use crate::error::{MsiError, Result};
use crate::execution::script_engine::session::ScriptSession;
use std::collections::HashMap;

/// Active error object in `VBScript` scope (`Err`).
#[derive(Debug, Clone, Default)]
pub struct VbErr {
    /// Numeric error code (`Err.Number`).
    pub number: i64,
    /// Error description (`Err.Description`).
    pub description: String,
}

impl VbErr {
    /// Resets the error status (`Err.Clear`).
    pub fn clear(&mut self) {
        self.number = 0;
        self.description.clear();
    }
}

/// Function or Subroutine definition in `VBScript`.
#[derive(Debug, Clone)]
pub(super) struct VbRoutine {
    /// Parameter names.
    pub(super) parameters: Vec<String>,
    /// Body statements.
    pub(super) body: Vec<VbStmt>,
    /// Whether this routine returns a value (`Function` vs `Sub`).
    pub(super) is_function: bool,
}

/// The `VBScript` execution engine.
#[derive(Debug, Default)]
pub struct VBScriptEngine {
    /// Variables map (lowercased keys).
    pub(super) variables: HashMap<String, Variant>,
    /// Routines map (lowercased keys).
    pub(super) routines: HashMap<String, VbRoutine>,
    /// Active `Err` object.
    pub(super) err: VbErr,
    /// Whether `On Error Resume Next` is active.
    pub(super) resume_next: bool,
    /// Whether an early `Exit Sub`/`Exit Function` was triggered.
    pub(super) exit_routine: bool,
}

impl VBScriptEngine {
    /// Creates a new [`VBScriptEngine`].
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates `VBScript` source code within the given [`ScriptSession`].
    ///
    /// # Arguments
    ///
    /// * `script` - The source text.
    /// * `session` - Active installer session automation object.
    ///
    /// # Returns
    ///
    /// Final evaluated [`Variant`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on syntax or execution failure.
    pub fn execute(&mut self, script: &str, session: &mut ScriptSession) -> Result<Variant> {
        let mut lexer = VbLexer::new(script);
        let tokens = lexer.tokenize_all()?;
        let mut parser = VbParser::new(tokens);
        let statements = parser.parse_program()?;

        let mut last_val = Variant::Empty;
        for stmt in &statements {
            if let Some(val) = self.eval_statement(stmt, session)? {
                last_val = val;
            }
        }
        Ok(last_val)
    }

    /// Retrieves variable value from local scope or session properties.
    ///
    /// # Arguments
    ///
    /// * `name` - Case-insensitive `VBScript` variable or MSI property identifier.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Bound [`Variant`] from built-in globals (`Session`, `Err`), local scope, or MSI session properties.
    pub(super) fn get_var(&self, name: &str, session: &ScriptSession) -> Variant {
        let lower = name.to_ascii_lowercase();
        if lower == "session" {
            return Variant::Object("Session".to_string());
        }
        if lower == "err" {
            return Variant::Object("Err".to_string());
        }
        if let Some(v) = self.variables.get(&lower) {
            return v.clone();
        }
        let prop_val = session.property(name);
        if !prop_val.is_empty() {
            return Variant::String(prop_val);
        }
        Variant::Empty
    }

    /// Assigns variable value in local scope and session property if public uppercase identifier.
    ///
    /// # Arguments
    ///
    /// * `name` - Variable identifier.
    /// * `val` - [`Variant`] value to store.
    /// * `session` - Active installer session state.
    pub(super) fn set_var(&mut self, name: &str, val: &Variant, session: &mut ScriptSession) {
        let lower = name.to_ascii_lowercase();
        self.variables.insert(lower, val.clone());
        if name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
        {
            session.set_property(name, &val.to_string_value());
        }
    }

    /// Raises an error adhering to active `On Error Resume Next` status.
    ///
    /// # Arguments
    ///
    /// * `line` - 1-based source line.
    /// * `col` - 1-based source column.
    /// * `msg` - Diagnostic message text.
    ///
    /// # Returns
    ///
    /// `Ok(())` when `On Error Resume Next` is active.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] when `resume_next` is disabled.
    pub(super) fn raise_error(&mut self, line: usize, col: usize, msg: &str) -> Result<()> {
        self.err.number = 5;
        self.err.description = msg.to_string();
        if self.resume_next {
            Ok(())
        } else {
            Err(MsiError::ScriptRuntimeError {
                line,
                col,
                message: msg.to_string(),
            })
        }
    }

    /// Evaluates a slice of statements sequentially until `exit_routine` is raised.
    ///
    /// # Arguments
    ///
    /// * `stmts` - Statement slice.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// `Ok(())` when all executed statements succeed.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if any statement fails.
    pub(super) fn eval_stmt_block(
        &mut self,
        stmts: &[VbStmt],
        session: &mut ScriptSession,
    ) -> Result<()> {
        for s in stmts {
            if self.exit_routine {
                break;
            }
            self.eval_statement(s, session)?;
        }
        Ok(())
    }

    /// Evaluates a single AST statement.
    ///
    /// # Arguments
    ///
    /// * `stmt` - Parsed [`VbStmt`] node.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// `Ok(Some(Variant))` when assignment or call produces a value; `Ok(None)` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or unhandled runtime errors.
    pub(super) fn eval_statement(
        &mut self,
        stmt: &VbStmt,
        session: &mut ScriptSession,
    ) -> Result<Option<Variant>> {
        match stmt {
            VbStmt::Dim(vars, line, col) => {
                session.consume_fuel(*line, *col)?;
                for v in vars {
                    self.set_var(v, &Variant::Empty, session);
                }
                Ok(None)
            }
            VbStmt::OnErrorResumeNext { line, col } => {
                session.consume_fuel(*line, *col)?;
                self.resume_next = true;
                Ok(None)
            }
            VbStmt::OnErrorGotoZero { line, col } => {
                session.consume_fuel(*line, *col)?;
                self.resume_next = false;
                Ok(None)
            }
            VbStmt::Assign {
                target,
                value,
                line,
                col,
            } => self.eval_assign_stmt(target, value, *line, *col, session),
            VbStmt::Call(expr) => Ok(Some(self.eval_expression(expr, session)?)),
            VbStmt::SubDecl {
                name,
                parameters,
                body,
                line,
                col,
            }
            | VbStmt::FunctionDecl {
                name,
                parameters,
                body,
                line,
                col,
            } => {
                session.consume_fuel(*line, *col)?;
                self.routines.insert(
                    name.to_ascii_lowercase(),
                    VbRoutine {
                        parameters: parameters.clone(),
                        body: body.clone(),
                        is_function: matches!(stmt, VbStmt::FunctionDecl { .. }),
                    },
                );
                Ok(None)
            }
            VbStmt::If {
                condition,
                then_branch,
                elseif_branches,
                else_branch,
                line,
                col,
            } => self.eval_if_stmt(
                condition,
                then_branch,
                elseif_branches,
                else_branch.as_deref(),
                *line,
                *col,
                session,
            ),
            VbStmt::While {
                condition,
                body,
                line,
                col,
            } => self.eval_while_stmt(condition, body, *line, *col, session),
            VbStmt::For {
                var_name,
                start,
                end,
                step,
                body,
                line,
                col,
            } => self.eval_for_stmt(
                var_name,
                start,
                end,
                step.as_ref(),
                body,
                *line,
                *col,
                session,
            ),
            VbStmt::ExitSub | VbStmt::ExitFunction => {
                self.exit_routine = true;
                Ok(None)
            }
        }
    }

    /// Evaluates `target = value` assignment statements, including `Session.Property("X") = val`.
    ///
    /// # Arguments
    ///
    /// * `target` - Left-hand side expression.
    /// * `value` - Right-hand side expression.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// `Ok(Some(Variant))` on assignment, or `Ok(None)` when skipped by `On Error Resume Next`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on invalid target without `On Error Resume Next`.
    fn eval_assign_stmt(
        &mut self,
        target: &VbExpr,
        value: &VbExpr,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<Option<Variant>> {
        session.consume_fuel(line, col)?;
        let val = self.eval_expression(value, session)?;
        match target {
            VbExpr::Identifier(id, _, _) => {
                self.set_var(id, &val, session);
                Ok(Some(val))
            }
            VbExpr::Call {
                callee, arguments, ..
            } => {
                if let VbExpr::MemberAccess { object, member, .. } = &**callee {
                    if let VbExpr::Identifier(obj_name, _, _) = &**object {
                        if obj_name.eq_ignore_ascii_case("session")
                            && member.eq_ignore_ascii_case("property")
                            && !arguments.is_empty()
                        {
                            let prop_name = self
                                .eval_expression(crate::error::slice_get(arguments, 0)?, session)?
                                .to_string_value();
                            session.set_property(&prop_name, &val.to_string_value());
                            return Ok(Some(val));
                        }
                    }
                }
                self.raise_error(line, col, "Invalid assignment target")?;
                Ok(None)
            }
            _ => {
                self.raise_error(line, col, "Invalid assignment target")?;
                Ok(None)
            }
        }
    }

    /// Evaluates `If ... Then ... ElseIf ... Else ... End If`.
    ///
    /// # Arguments
    ///
    /// * `condition` - Primary condition.
    /// * `then_branch` - `Then` statements.
    /// * `elseif_branches` - `(cond, body)` `ElseIf` clauses.
    /// * `else_branch` - Optional `Else` statements.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// `Ok(None)` when executed.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or body error.
    #[allow(
        clippy::too_many_arguments,
        reason = "Mirrors the AST fields of VbStmt::If plus source coordinates and session"
    )]
    fn eval_if_stmt(
        &mut self,
        condition: &VbExpr,
        then_branch: &[VbStmt],
        elseif_branches: &[(VbExpr, Vec<VbStmt>)],
        else_branch: Option<&[VbStmt]>,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<Option<Variant>> {
        session.consume_fuel(line, col)?;
        if self.eval_expression(condition, session)?.is_truthy() {
            self.eval_stmt_block(then_branch, session)?;
            return Ok(None);
        }
        for (elif_cond, elif_body) in elseif_branches {
            if self.eval_expression(elif_cond, session)?.is_truthy() {
                self.eval_stmt_block(elif_body, session)?;
                return Ok(None);
            }
        }
        if let Some(else_stmts) = else_branch {
            self.eval_stmt_block(else_stmts, session)?;
        }
        Ok(None)
    }

    /// Evaluates `While ... Wend`.
    ///
    /// # Arguments
    ///
    /// * `condition` - Loop condition expression.
    /// * `body` - Loop body statements.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// `Ok(None)` when the loop terminates.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or body error.
    fn eval_while_stmt(
        &mut self,
        condition: &VbExpr,
        body: &[VbStmt],
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<Option<Variant>> {
        while {
            session.consume_fuel(line, col)?;
            self.eval_expression(condition, session)?.is_truthy()
        } {
            self.eval_stmt_block(body, session)?;
            if self.exit_routine {
                break;
            }
        }
        Ok(None)
    }

    /// Evaluates `For var = start To end [Step step] ... Next`.
    ///
    /// # Arguments
    ///
    /// * `var_name` - Loop variable identifier.
    /// * `start` - Initial value expression.
    /// * `end` - Terminal bound expression.
    /// * `step` - Optional step increment expression.
    /// * `body` - Loop body statements.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// `Ok(None)` when the loop terminates.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or body error.
    #[allow(
        clippy::too_many_arguments,
        reason = "Mirrors the AST fields of VbStmt::For plus source coordinates and session"
    )]
    fn eval_for_stmt(
        &mut self,
        var_name: &str,
        start: &VbExpr,
        end: &VbExpr,
        step: Option<&VbExpr>,
        body: &[VbStmt],
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<Option<Variant>> {
        let start_val = self.eval_expression(start, session)?.to_integer();
        let end_val = self.eval_expression(end, session)?.to_integer();
        let step_val = if let Some(st) = step {
            self.eval_expression(st, session)?.to_integer()
        } else {
            1
        };

        let mut current = start_val;
        while if step_val >= 0 {
            current <= end_val
        } else {
            current >= end_val
        } {
            session.consume_fuel(line, col)?;
            self.set_var(var_name, &Variant::Integer(current), session);
            self.eval_stmt_block(body, session)?;
            if self.exit_routine {
                break;
            }
            current = current.saturating_add(step_val);
        }
        Ok(None)
    }

    /// Evaluates an expression AST node.
    ///
    /// # Arguments
    ///
    /// * `expr` - Parsed [`VbExpr`] AST node to evaluate.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Evaluated [`Variant`] produced by `expr`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or unhandled runtime errors.
    pub(super) fn eval_expression(
        &mut self,
        expr: &VbExpr,
        session: &mut ScriptSession,
    ) -> Result<Variant> {
        match expr {
            VbExpr::Literal(v, line, col) => {
                session.consume_fuel(*line, *col)?;
                Ok(v.clone())
            }
            VbExpr::Identifier(id, line, col) => {
                session.consume_fuel(*line, *col)?;
                Ok(self.get_var(id, session))
            }
            VbExpr::MemberAccess {
                object,
                member,
                line,
                col,
            } => self.eval_member_access(object, member, *line, *col, session),
            VbExpr::Call {
                callee,
                arguments,
                line,
                col,
            } => {
                session.consume_fuel(*line, *col)?;
                if let VbExpr::MemberAccess { object, member, .. } = &**callee {
                    let obj_val = self.eval_expression(object, session)?;
                    return call_method(self, obj_val, member, arguments, *line, *col, session);
                }
                if let VbExpr::Identifier(fn_name, _, _) = &**callee {
                    return call_function(self, fn_name, arguments, *line, *col, session);
                }
                Ok(Variant::Empty)
            }
            VbExpr::Unary {
                op,
                expr,
                line,
                col,
            } => {
                session.consume_fuel(*line, *col)?;
                let val = self.eval_expression(expr, session)?;
                match op {
                    VbUnaryOp::Negate => Ok(Variant::Integer(val.to_integer().saturating_neg())),
                    VbUnaryOp::Not => Ok(Variant::Boolean(!val.is_truthy())),
                }
            }
            VbExpr::Binary {
                op,
                left,
                right,
                line,
                col,
            } => self.eval_binary(*op, left, right, *line, *col, session),
        }
    }

    /// Evaluates `object.member` property access on `Session` and `Err`.
    ///
    /// # Arguments
    ///
    /// * `object` - Receiver expression.
    /// * `member` - Case-insensitive member name.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Member [`Variant`] value.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or receiver evaluation error.
    fn eval_member_access(
        &mut self,
        object: &VbExpr,
        member: &str,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<Variant> {
        session.consume_fuel(line, col)?;
        let obj_val = self.eval_expression(object, session)?;
        if let Variant::Object(name) = obj_val {
            if name.eq_ignore_ascii_case("session") {
                if member.eq_ignore_ascii_case("database") {
                    return Ok(Variant::Object("Database".to_string()));
                }
                return Ok(Variant::String(session.property(member)));
            }
            if name.eq_ignore_ascii_case("err") {
                if member.eq_ignore_ascii_case("number") {
                    return Ok(Variant::Integer(self.err.number));
                }
                if member.eq_ignore_ascii_case("description") {
                    return Ok(Variant::String(self.err.description.clone()));
                }
                if member.eq_ignore_ascii_case("clear") {
                    self.err.clear();
                    return Ok(Variant::Empty);
                }
            }
        }
        Ok(Variant::Empty)
    }

    /// Evaluates a binary operation, preserving short-circuiting for `And` and `Or`.
    ///
    /// # Arguments
    ///
    /// * `op` - [`VbBinaryOp`] variant.
    /// * `left` - Left operand expression.
    /// * `right` - Right operand expression.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Resulting [`Variant`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on division by zero or fuel exhaustion.
    fn eval_binary(
        &mut self,
        op: VbBinaryOp,
        left: &VbExpr,
        right: &VbExpr,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<Variant> {
        session.consume_fuel(line, col)?;
        let l_val = self.eval_expression(left, session)?;
        match op {
            VbBinaryOp::And => {
                if l_val.is_truthy() {
                    self.eval_expression(right, session)
                } else {
                    Ok(l_val)
                }
            }
            VbBinaryOp::Or => {
                if l_val.is_truthy() {
                    Ok(l_val)
                } else {
                    self.eval_expression(right, session)
                }
            }
            VbBinaryOp::Divide | VbBinaryOp::Mod => {
                let r_int = self.eval_expression(right, session)?.to_integer();
                if r_int == 0 {
                    self.raise_error(line, col, "Division by zero")?;
                    Ok(Variant::Integer(0))
                } else if op == VbBinaryOp::Divide {
                    Ok(Variant::Integer(
                        l_val.to_integer().checked_div(r_int).unwrap_or(0),
                    ))
                } else {
                    Ok(Variant::Integer(
                        l_val.to_integer().checked_rem(r_int).unwrap_or(0),
                    ))
                }
            }
            _ => {
                let r_val = self.eval_expression(right, session)?;
                Ok(eval_pure_binary(op, &l_val, &r_val))
            }
        }
    }
}

/// Evaluates pure non-failing `VBScript` binary operators (`+`, `-`, `*`, `&`, comparisons, `Xor`).
///
/// # Arguments
///
/// * `op` - [`VbBinaryOp`] variant.
/// * `l_val` - Evaluated left [`Variant`].
/// * `r_val` - Evaluated right [`Variant`].
///
/// # Returns
///
/// Resulting [`Variant`].
fn eval_pure_binary(op: VbBinaryOp, l_val: &Variant, r_val: &Variant) -> Variant {
    match op {
        VbBinaryOp::Add => Variant::Integer(l_val.to_integer().saturating_add(r_val.to_integer())),
        VbBinaryOp::Subtract => {
            Variant::Integer(l_val.to_integer().saturating_sub(r_val.to_integer()))
        }
        VbBinaryOp::Multiply => {
            Variant::Integer(l_val.to_integer().saturating_mul(r_val.to_integer()))
        }
        VbBinaryOp::Concat => Variant::String(format!(
            "{}{}",
            l_val.to_string_value(),
            r_val.to_string_value()
        )),
        VbBinaryOp::Equal => Variant::Boolean(l_val.to_string_value() == r_val.to_string_value()),
        VbBinaryOp::NotEqual => {
            Variant::Boolean(l_val.to_string_value() != r_val.to_string_value())
        }
        VbBinaryOp::Less => Variant::Boolean(l_val.to_integer() < r_val.to_integer()),
        VbBinaryOp::LessEqual => Variant::Boolean(l_val.to_integer() <= r_val.to_integer()),
        VbBinaryOp::Greater => Variant::Boolean(l_val.to_integer() > r_val.to_integer()),
        VbBinaryOp::GreaterEqual => Variant::Boolean(l_val.to_integer() >= r_val.to_integer()),
        _ => Variant::Boolean(l_val.is_truthy() ^ r_val.is_truthy()),
    }
}
