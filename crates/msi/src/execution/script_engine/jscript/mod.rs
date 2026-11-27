//! ECMAScript / `JScript` Pure-Rust Sandboxed Interpreter.
//!
//! Grounded in Microsoft Windows Installer specifications for `JScript` custom actions:
//! - Complete AST evaluator supporting variables, functions, control structures, and expressions.
//! - Binds the MSI `Session` automation object model directly into script execution scope:
//!   - `Session.Property(name)` / `Session.Property("NAME") = value`
//!   - `Session.EvaluateCondition(expr)`
//!   - `Session.Message(kind, text)`
//!   - `Session.Mode(modeId)`
//!   - `Session.DoAction(actionName)`
//!   - `Session.Database.TableExists(tableName)` / `Session.Database.RowCount(tableName)`
//! - Sandboxed execution: strictly in-memory, bounded recursion and execution fuel,
//!   and detailed line/column runtime error diagnostics with call stack tracking.

mod ast;
mod builtins;
mod interpreter;
mod lexer;
mod parser;

#[cfg(test)]
mod tests;

pub use ast::JsValue;
pub use interpreter::JScriptEngine;
