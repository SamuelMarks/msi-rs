//! Built-in `Session`, `Database`, `Err`, and intrinsic function implementations for `VBScript`.

use super::ast::{Variant, VbExpr};
use super::interpreter::VBScriptEngine;
use crate::error::{MsiError, Result};
use crate::execution::script_engine::session::ScriptSession;
use std::collections::HashMap;

/// Invokes a method on an automation object (`Session`, `Database`, or `Err`).
///
/// # Arguments
///
/// * `engine` - Active [`VBScriptEngine`].
/// * `target` - Receiver [`Variant`] automation object.
/// * `method` - Case-insensitive name of the method to invoke.
/// * `arguments` - Unevaluated call argument [`VbExpr`] slice.
/// * `line` - 1-based source line of the call site.
/// * `col` - 1-based source column of the call site.
/// * `session` - Active installer session state.
///
/// # Returns
///
/// Return [`Variant`] produced by `method` (or `Variant::Empty` under `On Error Resume Next`).
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on unknown method or unhandled `Err.Raise`.
#[allow(
    clippy::too_many_arguments,
    reason = "Passes receiver, method name, arguments, source coordinates, and session context"
)]
pub(super) fn call_method(
    engine: &mut VBScriptEngine,
    target: Variant,
    method: &str,
    arguments: &[VbExpr],
    line: usize,
    col: usize,
    session: &mut ScriptSession,
) -> Result<Variant> {
    if let Variant::Object(obj_name) = target {
        let mut evaluated_args = Vec::with_capacity(arguments.len());
        for arg in arguments {
            evaluated_args.push(engine.eval_expression(arg, session)?);
        }
        if obj_name.eq_ignore_ascii_case("session") {
            if let Some(res) = call_session_method(method, &evaluated_args, session) {
                return Ok(res);
            }
        } else if obj_name.eq_ignore_ascii_case("database") {
            if let Some(res) = call_database_method(method, &evaluated_args, session) {
                return Ok(res);
            }
        } else if obj_name.eq_ignore_ascii_case("err") {
            if let Some(res) = call_err_method(engine, method, &evaluated_args, line, col)? {
                return Ok(res);
            }
        }
    }
    engine.raise_error(line, col, &format!("Method '{method}' not found"))?;
    Ok(Variant::Empty)
}

/// Dispatches COM `Session` methods (`Property`, `EvaluateCondition`, `Message`, `Mode`, `DoAction`).
///
/// # Arguments
///
/// * `method` - Case-insensitive method name.
/// * `evaluated_args` - Evaluated [`Variant`] arguments.
/// * `session` - Active [`ScriptSession`].
///
/// # Returns
///
/// `Some(Variant)` if `method` matched a `Session` member; `None` otherwise.
fn call_session_method(
    method: &str,
    evaluated_args: &[Variant],
    session: &mut ScriptSession,
) -> Option<Variant> {
    if method.eq_ignore_ascii_case("property") {
        let prop = evaluated_args.first().map_or("", |v| match v {
            Variant::String(s) => s.as_str(),
            _ => "",
        });
        if evaluated_args.len() >= 2 {
            let val = evaluated_args
                .get(1)
                .cloned()
                .unwrap_or_default()
                .to_string_value();
            session.set_property(prop, &val);
            return Some(Variant::String(val));
        }
        return Some(Variant::String(session.property(prop)));
    }
    if method.eq_ignore_ascii_case("evaluatecondition") {
        let expr_str = evaluated_args
            .first()
            .map_or(String::new(), Variant::to_string_value);
        return Some(Variant::Integer(i64::from(
            session.evaluate_condition(&expr_str),
        )));
    }
    if method.eq_ignore_ascii_case("message") {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "MSI Session.Message kind flags are 32-bit signed integers"
        )]
        let kind = evaluated_args.first().map_or(0, Variant::to_integer) as i32;
        let text = evaluated_args
            .get(1)
            .map_or(String::new(), Variant::to_string_value);
        return Some(Variant::Integer(i64::from(session.message(kind, &text))));
    }
    if method.eq_ignore_ascii_case("mode") {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "MSI Session.Mode identifiers are small 32-bit integer constants"
        )]
        let mode_id = evaluated_args.first().map_or(0, Variant::to_integer) as i32;
        return Some(Variant::Boolean(session.mode(mode_id)));
    }
    if method.eq_ignore_ascii_case("doaction") {
        let action = evaluated_args
            .first()
            .map_or(String::new(), Variant::to_string_value);
        return Some(Variant::Integer(i64::from(session.do_action(&action))));
    }
    None
}

/// Dispatches `Session.Database` methods (`TableExists`, `RowCount`).
///
/// # Arguments
///
/// * `method` - Case-insensitive method name.
/// * `evaluated_args` - Evaluated [`Variant`] arguments.
/// * `session` - Active [`ScriptSession`].
///
/// # Returns
///
/// `Some(Variant)` if `method` matched a `Database` member; `None` otherwise.
fn call_database_method(
    method: &str,
    evaluated_args: &[Variant],
    session: &ScriptSession,
) -> Option<Variant> {
    let table = evaluated_args
        .first()
        .map_or(String::new(), Variant::to_string_value);
    if method.eq_ignore_ascii_case("tableexists") {
        return Some(Variant::Boolean(session.database().table_exists(&table)));
    }
    if method.eq_ignore_ascii_case("rowcount") {
        #[allow(
            clippy::cast_possible_wrap,
            reason = "In-memory MSI table row counts never exceed i64::MAX"
        )]
        return Some(Variant::Integer(session.database().row_count(&table) as i64));
    }
    None
}

/// Dispatches `Err` object methods (`Clear`, `Raise`).
///
/// # Arguments
///
/// * `engine` - Active [`VBScriptEngine`].
/// * `method` - Case-insensitive method name.
/// * `evaluated_args` - Evaluated [`Variant`] arguments.
/// * `line` - 1-based source line.
/// * `col` - 1-based source column.
///
/// # Returns
///
/// `Ok(Some(Variant::Empty))` if `method` matched `Clear`/`Raise`; `Ok(None)` otherwise.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] if `Err.Raise` runs without `On Error Resume Next`.
fn call_err_method(
    engine: &mut VBScriptEngine,
    method: &str,
    evaluated_args: &[Variant],
    line: usize,
    col: usize,
) -> Result<Option<Variant>> {
    if method.eq_ignore_ascii_case("clear") {
        engine.err.clear();
        return Ok(Some(Variant::Empty));
    }
    if method.eq_ignore_ascii_case("raise") {
        let num = evaluated_args.first().map_or(1, Variant::to_integer);
        let desc = evaluated_args
            .get(1)
            .map_or(String::new(), Variant::to_string_value);
        engine.err.number = num;
        engine.err.description.clone_from(&desc);
        if !engine.resume_next {
            return Err(MsiError::ScriptRuntimeError {
                line,
                col,
                message: format!("VBScript Err.Raise #{num}: {desc}"),
            });
        }
        return Ok(Some(Variant::Empty));
    }
    Ok(None)
}

/// Invokes a built-in intrinsic (`CInt`, `CLng`, `CStr`, `CBool`, `Len`, `UCase`, `LCase`, `Trim`, `MsgBox`)
/// or user-defined `Sub` / `Function`.
///
/// # Arguments
///
/// * `engine` - Active [`VBScriptEngine`].
/// * `name` - Case-insensitive function or subroutine identifier.
/// * `arguments` - Unevaluated call argument [`VbExpr`] slice.
/// * `line` - 1-based source line of the call site.
/// * `col` - 1-based source column of the call site.
/// * `session` - Active installer session state.
///
/// # Returns
///
/// Return [`Variant`] produced by `name`.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on undefined routine or unhandled body failure.
pub(super) fn call_function(
    engine: &mut VBScriptEngine,
    name: &str,
    arguments: &[VbExpr],
    line: usize,
    col: usize,
    session: &mut ScriptSession,
) -> Result<Variant> {
    let mut evaluated_args = Vec::with_capacity(arguments.len());
    for arg in arguments {
        evaluated_args.push(engine.eval_expression(arg, session)?);
    }

    let lower = name.to_ascii_lowercase();
    if let Some(intrinsic) = eval_intrinsic(&lower, &evaluated_args, session) {
        return Ok(intrinsic);
    }

    let Some(routine) = engine.routines.get(&lower).cloned() else {
        engine.raise_error(line, col, &format!("Undefined VBScript function '{name}'"))?;
        return Ok(Variant::Empty);
    };

    session.push_call(name);
    let mut saved_vars = HashMap::new();
    for (i, param) in routine.parameters.iter().enumerate() {
        let p_lower = param.to_ascii_lowercase();
        let arg_val = evaluated_args.get(i).cloned().unwrap_or(Variant::Empty);
        if let Some(old) = engine.variables.insert(p_lower.clone(), arg_val) {
            saved_vars.insert(p_lower, old);
        }
    }
    if routine.is_function {
        engine.variables.insert(lower.clone(), Variant::Empty);
    }
    for stmt in &routine.body {
        engine.eval_statement(stmt, session)?;
        if engine.exit_routine {
            break;
        }
    }
    engine.exit_routine = false;
    let ret = if routine.is_function {
        engine
            .variables
            .get(&lower)
            .cloned()
            .unwrap_or(Variant::Empty)
    } else {
        Variant::Empty
    };
    for (k, v) in saved_vars {
        engine.variables.insert(k, v);
    }
    session.pop_call();
    Ok(ret)
}

/// Evaluates `VBScript` intrinsic global functions when `lower` matches one.
///
/// # Arguments
///
/// * `lower` - Lowercased function identifier.
/// * `evaluated_args` - Evaluated [`Variant`] arguments.
/// * `session` - Active [`ScriptSession`] (for `MsgBox`).
///
/// # Returns
///
/// `Some(Variant)` if `lower` is an intrinsic; `None` otherwise.
fn eval_intrinsic(
    lower: &str,
    evaluated_args: &[Variant],
    session: &mut ScriptSession,
) -> Option<Variant> {
    match lower {
        "cint" | "clng" => Some(Variant::Integer(
            evaluated_args.first().map_or(0, Variant::to_integer),
        )),
        "cstr" => Some(Variant::String(
            evaluated_args
                .first()
                .map_or(String::new(), Variant::to_string_value),
        )),
        "cbool" => Some(Variant::Boolean(
            evaluated_args.first().is_some_and(Variant::is_truthy),
        )),
        "len" => {
            let s = evaluated_args
                .first()
                .map_or(String::new(), Variant::to_string_value);
            #[allow(
                clippy::cast_possible_wrap,
                reason = "In-memory VBScript string byte lengths fit in i64"
            )]
            Some(Variant::Integer(s.len() as i64))
        }
        "ucase" => Some(Variant::String(
            evaluated_args
                .first()
                .map_or(String::new(), Variant::to_string_value)
                .to_uppercase(),
        )),
        "lcase" => Some(Variant::String(
            evaluated_args
                .first()
                .map_or(String::new(), Variant::to_string_value)
                .to_lowercase(),
        )),
        "trim" => Some(Variant::String(
            evaluated_args
                .first()
                .map_or(String::new(), Variant::to_string_value)
                .trim()
                .to_string(),
        )),
        "msgbox" => {
            let s = evaluated_args
                .first()
                .map_or(String::new(), Variant::to_string_value);
            session.message(0, &s);
            Some(Variant::Integer(1))
        }
        _ => None,
    }
}
