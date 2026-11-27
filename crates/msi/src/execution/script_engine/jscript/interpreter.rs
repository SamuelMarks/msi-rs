//! `JScript` AST interpreter (`JScriptEngine`), lexical scope chain, and expression evaluator.

use super::ast::{eval_eager_binary, BinaryOp, Expr, JsValue, Stmt, UnaryOp};
use super::builtins::{call_function, call_method};
use super::lexer::Lexer;
use super::parser::Parser;
use crate::error::{MsiError, Result};
use crate::execution::script_engine::session::ScriptSession;
use std::collections::HashMap;

/// Function definition stored in execution environment.
#[derive(Debug, Clone)]
pub(super) struct FunctionDef {
    /// Parameter names.
    pub(super) parameters: Vec<String>,
    /// Body statements.
    pub(super) body: Vec<Stmt>,
}

/// Environment frame storing variables and functions.
#[derive(Debug, Clone, Default)]
pub(super) struct Environment {
    /// Local variables map.
    pub(super) variables: HashMap<String, JsValue>,
    /// Function definitions map.
    pub(super) functions: HashMap<String, FunctionDef>,
}

/// Checks whether a variable identifier represents an MSI public uppercase property.
///
/// # Arguments
///
/// * `name` - Variable identifier string.
///
/// # Returns
///
/// `true` if every character is uppercase ASCII, `_`, or an ASCII digit.
fn is_public_property_ident(name: &str) -> bool {
    name.chars()
        .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
}

/// The `JScript` / ECMAScript execution engine.
#[derive(Debug, Default)]
pub struct JScriptEngine {
    /// Environment stack for scoping.
    pub(super) env_stack: Vec<Environment>,
}

impl JScriptEngine {
    /// Creates a new [`JScriptEngine`].
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            env_stack: vec![Environment::default()],
        }
    }

    /// Evaluates `JScript` code within the given [`ScriptSession`].
    ///
    /// # Arguments
    ///
    /// * `script` - The source code to execute.
    /// * `session` - The active installer session object.
    ///
    /// # Returns
    ///
    /// The final result [`JsValue`] of the script.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on syntax or execution failure.
    pub fn execute(&mut self, script: &str, session: &mut ScriptSession) -> Result<JsValue> {
        let mut lexer = Lexer::new(script);
        let tokens = lexer.tokenize_all()?;
        let mut parser = Parser::new(tokens);
        let program = parser.parse_program()?;

        let mut last_val = JsValue::Undefined;
        for stmt in &program {
            if let Some(val) = self.eval_statement(stmt, session)? {
                last_val = val;
            }
        }
        Ok(last_val)
    }

    /// Looks up variable by name in current scope chain or `Session` public properties.
    ///
    /// # Arguments
    ///
    /// * `name` - Identifier name to resolve.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// `Some(JsValue)` if found, or `None` if unbound.
    pub(super) fn lookup_var(&self, name: &str, session: &ScriptSession) -> Option<JsValue> {
        if name == "Session" {
            return Some(JsValue::SessionObject);
        }
        if name == "Math" {
            return Some(JsValue::MathObject);
        }
        for frame in self.env_stack.iter().rev() {
            if let Some(val) = frame.variables.get(name) {
                return Some(val.clone());
            }
        }
        let prop_val = session.property(name);
        if !prop_val.is_empty() {
            return Some(JsValue::String(prop_val));
        }
        None
    }

    /// Sets variable in current scope chain and mirrors uppercase identifiers into `Session`.
    ///
    /// # Arguments
    ///
    /// * `name` - Variable identifier name.
    /// * `value` - Value to assign.
    /// * `session` - Active installer session state.
    pub(super) fn set_var(&mut self, name: &str, value: &JsValue, session: &mut ScriptSession) {
        for frame in self.env_stack.iter_mut().rev() {
            if frame.variables.contains_key(name) {
                frame.variables.insert(name.to_string(), value.clone());
                if is_public_property_ident(name) {
                    session.set_property(name, &value.to_string_value());
                }
                return;
            }
        }
        if let Some(global) = self.env_stack.first_mut() {
            global.variables.insert(name.to_string(), value.clone());
        }
        if is_public_property_ident(name) {
            session.set_property(name, &value.to_string_value());
        }
    }

    /// Evaluates a single AST statement.
    ///
    /// # Arguments
    ///
    /// * `stmt` - Parsed [`Stmt`] node.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// `Ok(Some(JsValue))` when an expression or `return` produces a value; `Ok(None)` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or runtime failure.
    pub(super) fn eval_statement(
        &mut self,
        stmt: &Stmt,
        session: &mut ScriptSession,
    ) -> Result<Option<JsValue>> {
        match stmt {
            Stmt::VarDecl {
                name,
                init,
                line,
                col,
            } => {
                session.consume_fuel(*line, *col)?;
                let val = match init {
                    Some(expr) => self.eval_expression(expr, session)?,
                    None => JsValue::Undefined,
                };
                if let Some(current) = self.env_stack.last_mut() {
                    current.variables.insert(name.clone(), val.clone());
                }
                if is_public_property_ident(name) {
                    session.set_property(name, &val.to_string_value());
                }
                Ok(None)
            }
            Stmt::Expr(expr) => Ok(Some(self.eval_expression(expr, session)?)),
            Stmt::Block(stmts) => self.eval_block_stmt(stmts, session),
            Stmt::If {
                condition,
                then_branch,
                else_branch,
                line,
                col,
            } => {
                session.consume_fuel(*line, *col)?;
                if self.eval_expression(condition, session)?.is_truthy() {
                    self.eval_statement(then_branch, session)
                } else if let Some(else_b) = else_branch {
                    self.eval_statement(else_b, session)
                } else {
                    Ok(None)
                }
            }
            Stmt::While {
                condition,
                body,
                line,
                col,
            } => self.eval_while_stmt(condition, body, *line, *col, session),
            Stmt::For {
                init,
                condition,
                step,
                body,
                line,
                col,
            } => self.eval_for_stmt(
                init.as_deref(),
                condition.as_ref(),
                step.as_ref(),
                body,
                *line,
                *col,
                session,
            ),
            Stmt::FunctionDecl {
                name,
                parameters,
                body,
                line,
                col,
            } => {
                session.consume_fuel(*line, *col)?;
                if let Some(global) = self.env_stack.first_mut() {
                    global.functions.insert(
                        name.clone(),
                        FunctionDef {
                            parameters: parameters.clone(),
                            body: body.clone(),
                        },
                    );
                }
                Ok(None)
            }
            Stmt::Return { value, line, col } => {
                session.consume_fuel(*line, *col)?;
                let ret_val = match value {
                    Some(expr) => self.eval_expression(expr, session)?,
                    None => JsValue::Undefined,
                };
                Ok(Some(ret_val))
            }
        }
    }

    /// Evaluates a `{ ... }` block inside a fresh lexical scope frame.
    ///
    /// # Arguments
    ///
    /// * `stmts` - Statements inside the block.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Last non-`None` statement result inside the block, if any.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if any inner statement fails.
    fn eval_block_stmt(
        &mut self,
        stmts: &[Stmt],
        session: &mut ScriptSession,
    ) -> Result<Option<JsValue>> {
        self.env_stack.push(Environment::default());
        let mut ret = None;
        for s in stmts {
            if let Some(val) = self.eval_statement(s, session)? {
                ret = Some(val);
            }
        }
        self.env_stack.pop();
        Ok(ret)
    }

    /// Evaluates a `while` loop statement.
    ///
    /// # Arguments
    ///
    /// * `condition` - Loop guard expression.
    /// * `body` - Loop body statement.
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
        condition: &Expr,
        body: &Stmt,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<Option<JsValue>> {
        loop {
            session.consume_fuel(line, col)?;
            if !self.eval_expression(condition, session)?.is_truthy() {
                break;
            }
            let _unused = self.eval_statement(body, session)?;
        }
        Ok(None)
    }

    /// Evaluates a `for` loop statement.
    ///
    /// # Arguments
    ///
    /// * `init` - Optional initialization statement.
    /// * `condition` - Optional loop guard expression.
    /// * `step` - Optional post-iteration step expression.
    /// * `body` - Loop body statement.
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
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or clause/body error.
    #[allow(
        clippy::too_many_arguments,
        reason = "Mirrors the AST fields of Stmt::For plus source coordinates and session"
    )]
    fn eval_for_stmt(
        &mut self,
        init: Option<&Stmt>,
        condition: Option<&Expr>,
        step: Option<&Expr>,
        body: &Stmt,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<Option<JsValue>> {
        if let Some(init_stmt) = init {
            self.eval_statement(init_stmt, session)?;
        }
        loop {
            session.consume_fuel(line, col)?;
            if let Some(cond_expr) = condition {
                if !self.eval_expression(cond_expr, session)?.is_truthy() {
                    break;
                }
            }
            self.eval_statement(body, session)?;
            if let Some(step_expr) = step {
                self.eval_expression(step_expr, session)?;
            }
        }
        Ok(None)
    }

    /// Evaluates an expression AST node.
    ///
    /// # Arguments
    ///
    /// * `expr` - Parsed [`Expr`] AST node to evaluate.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Evaluated [`JsValue`] produced by `expr`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion, invalid callees, or invalid assignments.
    pub(super) fn eval_expression(
        &mut self,
        expr: &Expr,
        session: &mut ScriptSession,
    ) -> Result<JsValue> {
        match expr {
            Expr::Literal(val, line, col) => {
                session.consume_fuel(*line, *col)?;
                Ok(val.clone())
            }
            Expr::Identifier(id, line, col) => {
                session.consume_fuel(*line, *col)?;
                Ok(self.lookup_var(id, session).unwrap_or(JsValue::Undefined))
            }
            Expr::MemberAccess {
                object,
                property,
                line,
                col,
            } => self.eval_member_access(object, property, *line, *col, session),
            Expr::IndexAccess {
                object,
                index,
                line,
                col,
            } => self.eval_index_access(object, index, *line, *col, session),
            Expr::Call {
                callee,
                arguments,
                line,
                col,
            } => self.eval_call(callee, arguments, *line, *col, session),
            Expr::Unary {
                op,
                expr,
                line,
                col,
            } => self.eval_unary(*op, expr, *line, *col, session),
            Expr::Binary {
                op,
                left,
                right,
                line,
                col,
            } => self.eval_binary(*op, left, right, *line, *col, session),
            Expr::Assign {
                target,
                value,
                line,
                col,
            } => self.eval_assign(target, value, *line, *col, session),
            Expr::Ternary {
                condition,
                true_expr,
                false_expr,
                line,
                col,
            } => {
                session.consume_fuel(*line, *col)?;
                if self.eval_expression(condition, session)?.is_truthy() {
                    self.eval_expression(true_expr, session)
                } else {
                    self.eval_expression(false_expr, session)
                }
            }
        }
    }

    /// Evaluates `object.property` dot member access.
    ///
    /// # Arguments
    ///
    /// * `object` - Receiver expression.
    /// * `property` - Member identifier.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Resolved property [`JsValue`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or receiver evaluation failure.
    fn eval_member_access(
        &mut self,
        object: &Expr,
        property: &str,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<JsValue> {
        session.consume_fuel(line, col)?;
        let obj_val = self.eval_expression(object, session)?;
        match obj_val {
            JsValue::SessionObject => {
                if property == "Database" {
                    Ok(JsValue::DatabaseObject)
                } else {
                    Ok(JsValue::String(session.property(property)))
                }
            }
            JsValue::DatabaseObject | JsValue::MathObject => {
                Ok(JsValue::String(property.to_string()))
            }
            JsValue::String(s) => {
                if property == "length" {
                    #[allow(
                        clippy::cast_precision_loss,
                        reason = "ECMAScript numbers represent string lengths as IEEE-754 f64"
                    )]
                    Ok(JsValue::Number(s.len() as f64))
                } else {
                    Ok(JsValue::Undefined)
                }
            }
            JsValue::Object(map) => Ok(map.get(property).cloned().unwrap_or(JsValue::Undefined)),
            _ => Ok(JsValue::Undefined),
        }
    }

    /// Evaluates `object[index]` bracket member access.
    ///
    /// # Arguments
    ///
    /// * `object` - Receiver expression.
    /// * `index` - Index expression.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Resolved element/property [`JsValue`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or sub-expression failure.
    fn eval_index_access(
        &mut self,
        object: &Expr,
        index: &Expr,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<JsValue> {
        session.consume_fuel(line, col)?;
        let obj_val = self.eval_expression(object, session)?;
        let idx_val = self.eval_expression(index, session)?;
        match obj_val {
            JsValue::SessionObject => Ok(JsValue::String(
                session.property(&idx_val.to_string_value()),
            )),
            JsValue::Object(map) => Ok(map
                .get(&idx_val.to_string_value())
                .cloned()
                .unwrap_or(JsValue::Undefined)),
            _ => Ok(JsValue::Undefined),
        }
    }

    /// Evaluates a function or method call expression.
    ///
    /// # Arguments
    ///
    /// * `callee` - Callee expression.
    /// * `arguments` - Unevaluated argument slice.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Call return [`JsValue`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if `callee` is not callable or invocation fails.
    fn eval_call(
        &mut self,
        callee: &Expr,
        arguments: &[Expr],
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<JsValue> {
        session.consume_fuel(line, col)?;
        if let Expr::MemberAccess {
            object, property, ..
        } = callee
        {
            let obj_val = self.eval_expression(object, session)?;
            return call_method(self, &obj_val, property, arguments, line, col, session);
        }
        if let Expr::Identifier(fn_name, _, _) = callee {
            let mut evaluated_args = Vec::new();
            for arg in arguments {
                evaluated_args.push(self.eval_expression(arg, session)?);
            }
            return call_function(self, fn_name, &evaluated_args, line, col, session);
        }
        Err(MsiError::ScriptRuntimeError {
            line,
            col,
            message: "Invalid callee in function call".to_string(),
        })
    }

    /// Evaluates a prefix or postfix unary operation.
    ///
    /// # Arguments
    ///
    /// * `op` - [`UnaryOp`] variant.
    /// * `expr` - Operand expression.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Resulting [`JsValue`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or operand failure.
    fn eval_unary(
        &mut self,
        op: UnaryOp,
        expr: &Expr,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<JsValue> {
        session.consume_fuel(line, col)?;
        let val = self.eval_expression(expr, session)?;
        match op {
            UnaryOp::Negate => Ok(JsValue::Number(-val.to_number())),
            UnaryOp::Not => Ok(JsValue::Boolean(!val.is_truthy())),
            UnaryOp::PreIncrement => {
                let new_num = val.to_number() + 1.0;
                if let Expr::Identifier(id, _, _) = expr {
                    self.set_var(id, &JsValue::Number(new_num), session);
                }
                Ok(JsValue::Number(new_num))
            }
            UnaryOp::PreDecrement => {
                let new_num = val.to_number() - 1.0;
                if let Expr::Identifier(id, _, _) = expr {
                    self.set_var(id, &JsValue::Number(new_num), session);
                }
                Ok(JsValue::Number(new_num))
            }
            UnaryOp::PostIncrement => {
                let old_num = val.to_number();
                if let Expr::Identifier(id, _, _) = expr {
                    self.set_var(id, &JsValue::Number(old_num + 1.0), session);
                }
                Ok(JsValue::Number(old_num))
            }
            UnaryOp::PostDecrement => {
                let old_num = val.to_number();
                if let Expr::Identifier(id, _, _) = expr {
                    self.set_var(id, &JsValue::Number(old_num - 1.0), session);
                }
                Ok(JsValue::Number(old_num))
            }
        }
    }

    /// Evaluates a binary operation, preserving short-circuit semantics for `&&` and `||`.
    ///
    /// # Arguments
    ///
    /// * `op` - [`BinaryOp`] variant.
    /// * `left` - Left operand expression.
    /// * `right` - Right operand expression.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Resulting [`JsValue`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] on fuel exhaustion or operand failure.
    fn eval_binary(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<JsValue> {
        session.consume_fuel(line, col)?;
        let l_val = self.eval_expression(left, session)?;
        match op {
            BinaryOp::And => {
                if l_val.is_truthy() {
                    self.eval_expression(right, session)
                } else {
                    Ok(l_val)
                }
            }
            BinaryOp::Or => {
                if l_val.is_truthy() {
                    Ok(l_val)
                } else {
                    self.eval_expression(right, session)
                }
            }
            _ => {
                let r_val = self.eval_expression(right, session)?;
                Ok(eval_eager_binary(op, &l_val, &r_val))
            }
        }
    }

    /// Evaluates an assignment expression (`=`, `+=`, `-=`), including `Session.Property("X") = val`.
    ///
    /// # Arguments
    ///
    /// * `target` - Left-hand side target expression.
    /// * `value` - Right-hand side value expression.
    /// * `line` - 1-based line number.
    /// * `col` - 1-based column number.
    /// * `session` - Active installer session state.
    ///
    /// # Returns
    ///
    /// Assigned [`JsValue`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ScriptRuntimeError`] if `target` is not a valid assignment target.
    fn eval_assign(
        &mut self,
        target: &Expr,
        value: &Expr,
        line: usize,
        col: usize,
        session: &mut ScriptSession,
    ) -> Result<JsValue> {
        session.consume_fuel(line, col)?;
        let eval_val = self.eval_expression(value, session)?;
        match target {
            Expr::Identifier(id, _, _) => {
                self.set_var(id, &eval_val, session);
                Ok(eval_val)
            }
            Expr::MemberAccess {
                object, property, ..
            } => {
                let obj_val = self.eval_expression(object, session)?;
                if matches!(obj_val, JsValue::SessionObject) {
                    session.set_property(property, &eval_val.to_string_value());
                }
                Ok(eval_val)
            }
            Expr::Call {
                callee, arguments, ..
            } => {
                if let Expr::MemberAccess {
                    object, property, ..
                } = &**callee
                {
                    let obj_val = self.eval_expression(object, session)?;
                    if matches!(obj_val, JsValue::SessionObject)
                        && property == "Property"
                        && !arguments.is_empty()
                    {
                        let prop_name = self
                            .eval_expression(crate::error::slice_get(arguments, 0)?, session)?
                            .to_string_value();
                        session.set_property(&prop_name, &eval_val.to_string_value());
                        return Ok(eval_val);
                    }
                }
                Err(MsiError::ScriptRuntimeError {
                    line,
                    col,
                    message: "Invalid left-hand side assignment target".to_string(),
                })
            }
            Expr::IndexAccess { object, index, .. } => {
                let obj_val = self.eval_expression(object, session)?;
                let idx_val = self.eval_expression(index, session)?;
                if matches!(obj_val, JsValue::SessionObject) {
                    session.set_property(&idx_val.to_string_value(), &eval_val.to_string_value());
                }
                Ok(eval_val)
            }
            _ => Err(MsiError::ScriptRuntimeError {
                line,
                col,
                message: "Invalid left-hand side assignment target".to_string(),
            }),
        }
    }
}
