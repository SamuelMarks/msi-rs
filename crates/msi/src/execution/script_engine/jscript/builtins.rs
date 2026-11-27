//! Built-in `Session`, `Database`, `Math`, and global function implementations for `JScript`.

use super::ast::{Expr, JsValue};
use super::interpreter::{Environment, JScriptEngine};
use crate::error::{MsiError, Result};
use crate::execution::script_engine::session::ScriptSession;

/// Evaluates an argument slice sequentially using `engine`.
///
/// # Arguments
///
/// * `engine` - Active [`JScriptEngine`].
/// * `arguments` - Unevaluated [`Expr`] argument slice.
/// * `session` - Active [`ScriptSession`].
///
/// # Returns
///
/// Evaluated [`JsValue`] vector.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] if any argument expression fails.
fn evaluate_arg_list(
    engine: &mut JScriptEngine,
    arguments: &[Expr],
    session: &mut ScriptSession,
) -> Result<Vec<JsValue>> {
    let mut evaluated = Vec::with_capacity(arguments.len());
    for arg in arguments {
        evaluated.push(engine.eval_expression(arg, session)?);
    }
    Ok(evaluated)
}

/// Invokes a method on a built-in `Session`, `Database`, or `Math` object.
///
/// # Arguments
///
/// * `engine` - Active [`JScriptEngine`].
/// * `target` - Receiver [`JsValue`] object.
/// * `method` - Method name to invoke.
/// * `arguments` - Unevaluated call argument [`Expr`] slice.
/// * `line` - 1-based source line of the call site.
/// * `col` - 1-based source column of the call site.
/// * `session` - Active installer session state.
///
/// # Returns
///
/// Return [`JsValue`] produced by `method`.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] if `target` is non-object or `method` is unknown.
#[allow(
    clippy::too_many_arguments,
    reason = "Passes receiver, method name, arguments, source coordinates, and session context"
)]
pub(super) fn call_method(
    engine: &mut JScriptEngine,
    target: &JsValue,
    method: &str,
    arguments: &[Expr],
    line: usize,
    col: usize,
    session: &mut ScriptSession,
) -> Result<JsValue> {
    match target {
        JsValue::SessionObject => {
            let args = evaluate_arg_list(engine, arguments, session)?;
            call_session_method(method, &args, line, col, session)
        }
        JsValue::DatabaseObject => {
            let args = evaluate_arg_list(engine, arguments, session)?;
            call_database_method(method, &args, line, col, session)
        }
        JsValue::MathObject => {
            let args = evaluate_arg_list(engine, arguments, session)?;
            call_math_method(method, &args, line, col)
        }
        _ => Err(MsiError::ScriptRuntimeError {
            line,
            col,
            message: format!("Cannot call method '{method}' on non-object"),
        }),
    }
}

/// Dispatches methods on the MSI `Session` automation object.
///
/// # Arguments
///
/// * `method` - Method name (`Property`, `EvaluateCondition`, `Message`, `Mode`, `DoAction`).
/// * `args` - Evaluated [`JsValue`] arguments.
/// * `line` - 1-based source line.
/// * `col` - 1-based source column.
/// * `session` - Active [`ScriptSession`].
///
/// # Returns
///
/// Resulting [`JsValue`].
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] if `method` is not recognized.
fn call_session_method(
    method: &str,
    args: &[JsValue],
    line: usize,
    col: usize,
    session: &mut ScriptSession,
) -> Result<JsValue> {
    match method {
        "Property" => {
            let prop_name = args.first().map_or("", |v| match v {
                JsValue::String(s) => s.as_str(),
                _ => "",
            });
            if args.len() >= 2 {
                let prop_val = crate::error::slice_get(args, 1)?.to_string_value();
                session.set_property(prop_name, &prop_val);
                Ok(JsValue::String(prop_val))
            } else {
                Ok(JsValue::String(session.property(prop_name)))
            }
        }
        "EvaluateCondition" => {
            let expr_str = args.first().map_or(String::new(), JsValue::to_string_value);
            Ok(JsValue::Number(f64::from(
                session.evaluate_condition(&expr_str),
            )))
        }
        "Message" => {
            #[allow(
                clippy::cast_possible_truncation,
                reason = "MSI Session.Message kind flags are 32-bit signed integers"
            )]
            let kind = args.first().map_or(0.0, JsValue::to_number) as i32;
            let text = args.get(1).map_or(String::new(), JsValue::to_string_value);
            Ok(JsValue::Number(f64::from(session.message(kind, &text))))
        }
        "Mode" => {
            #[allow(
                clippy::cast_possible_truncation,
                reason = "MSI Session.Mode identifiers are small 32-bit integer constants"
            )]
            let mode_id = args.first().map_or(0.0, JsValue::to_number) as i32;
            Ok(JsValue::Boolean(session.mode(mode_id)))
        }
        "DoAction" => {
            let action_name = args.first().map_or(String::new(), JsValue::to_string_value);
            Ok(JsValue::Number(f64::from(session.do_action(&action_name))))
        }
        _ => Err(MsiError::ScriptRuntimeError {
            line,
            col,
            message: format!("Unknown method '{method}' on Session object"),
        }),
    }
}

/// Dispatches methods on `Session.Database` (`TableExists`, `RowCount`).
///
/// # Arguments
///
/// * `method` - Method name.
/// * `args` - Evaluated [`JsValue`] arguments.
/// * `line` - 1-based source line.
/// * `col` - 1-based source column.
/// * `session` - Active [`ScriptSession`].
///
/// # Returns
///
/// Resulting [`JsValue`].
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] if `method` is unknown.
fn call_database_method(
    method: &str,
    args: &[JsValue],
    line: usize,
    col: usize,
    session: &ScriptSession,
) -> Result<JsValue> {
    let table_name = args.first().map_or(String::new(), JsValue::to_string_value);
    match method {
        "TableExists" => Ok(JsValue::Boolean(
            session.database().table_exists(&table_name),
        )),
        "RowCount" => {
            #[allow(
                clippy::cast_precision_loss,
                reason = "ECMAScript represents integer row counts as IEEE-754 f64"
            )]
            let count = session.database().row_count(&table_name) as f64;
            Ok(JsValue::Number(count))
        }
        _ => Err(MsiError::ScriptRuntimeError {
            line,
            col,
            message: format!("Unknown method '{method}' on Database object"),
        }),
    }
}

/// Dispatches methods on the built-in `Math` object (`floor`, `ceil`, `round`, `abs`, `max`, `min`).
///
/// # Arguments
///
/// * `method` - `Math` method name.
/// * `args` - Evaluated [`JsValue`] arguments.
/// * `line` - 1-based source line.
/// * `col` - 1-based source column.
///
/// # Returns
///
/// Resulting numeric [`JsValue`].
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] if `method` is unknown.
fn call_math_method(method: &str, args: &[JsValue], line: usize, col: usize) -> Result<JsValue> {
    let first_num = args.first().map_or(0.0, JsValue::to_number);
    match method {
        "floor" => Ok(JsValue::Number(first_num.floor())),
        "ceil" => Ok(JsValue::Number(first_num.ceil())),
        "round" => Ok(JsValue::Number(first_num.round())),
        "abs" => Ok(JsValue::Number(first_num.abs())),
        "max" => {
            let second_num = args.get(1).map_or(0.0, JsValue::to_number);
            Ok(JsValue::Number(first_num.max(second_num)))
        }
        "min" => {
            let second_num = args.get(1).map_or(0.0, JsValue::to_number);
            Ok(JsValue::Number(first_num.min(second_num)))
        }
        _ => Err(MsiError::ScriptRuntimeError {
            line,
            col,
            message: format!("Unknown method '{method}' on Math object"),
        }),
    }
}

/// Invokes a global built-in (`parseInt`, `parseFloat`, `String`, `isNaN`) or user-defined function.
///
/// # Arguments
///
/// * `engine` - Active [`JScriptEngine`].
/// * `name` - Global built-in or user-defined function identifier.
/// * `args` - Evaluated positional [`JsValue`] arguments.
/// * `line` - 1-based source line of the call site.
/// * `col` - 1-based source column of the call site.
/// * `session` - Active installer session state.
///
/// # Returns
///
/// Return [`JsValue`] produced by `name`.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] if `name` is undefined or body evaluation fails.
pub(super) fn call_function(
    engine: &mut JScriptEngine,
    name: &str,
    args: &[JsValue],
    line: usize,
    col: usize,
    session: &mut ScriptSession,
) -> Result<JsValue> {
    match name {
        "parseInt" => {
            let s = args.first().map_or(String::new(), JsValue::to_string_value);
            #[allow(
                clippy::cast_precision_loss,
                reason = "ECMAScript parseInt returns IEEE-754 f64"
            )]
            let val = s.trim().parse::<i64>().map_or(f64::NAN, |i| i as f64);
            Ok(JsValue::Number(val))
        }
        "parseFloat" => {
            let s = args.first().map_or(String::new(), JsValue::to_string_value);
            let val = s.trim().parse::<f64>().unwrap_or(f64::NAN);
            Ok(JsValue::Number(val))
        }
        "String" => Ok(JsValue::String(
            args.first().map_or(String::new(), JsValue::to_string_value),
        )),
        "isNaN" => {
            let n = args.first().map_or(f64::NAN, JsValue::to_number);
            Ok(JsValue::Boolean(n.is_nan()))
        }
        _ => {
            let fn_def = engine
                .env_stack
                .first()
                .and_then(|g| g.functions.get(name).cloned());
            let Some(def) = fn_def else {
                return Err(MsiError::ScriptRuntimeError {
                    line,
                    col,
                    message: format!("Undefined function '{name}'"),
                });
            };
            session.push_call(name);
            let mut call_env = Environment::default();
            for (i, param) in def.parameters.iter().enumerate() {
                let arg_val = args.get(i).cloned().unwrap_or(JsValue::Undefined);
                call_env.variables.insert(param.clone(), arg_val);
            }
            engine.env_stack.push(call_env);
            let mut ret = JsValue::Undefined;
            for stmt in &def.body {
                if let Some(val) = engine.eval_statement(stmt, session)? {
                    ret = val;
                    break;
                }
            }
            engine.env_stack.pop();
            session.pop_call();
            Ok(ret)
        }
    }
}
