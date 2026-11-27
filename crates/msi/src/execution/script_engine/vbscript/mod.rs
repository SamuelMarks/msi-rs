//! `VBScript` Pure-Rust Sandboxed Interpreter.
//!
//! Implements Microsoft Windows Installer `VBScript` custom action runtime specifications:
//! - Complete case-insensitive lexer, AST parser, and runtime evaluator.
//! - Subroutines (`Sub ... End Sub`), functions (`Function ... End Function`), control flow
//!   (`If ... Then ... ElseIf ... Else ... End If`, `While ... Wend`, `For ... To ... Next`).
//! - Variable model supporting COM `Variant` types: `Empty`, `Null`, `Integer`, `String`, `Boolean`.
//! - Standard COM `Session` automation object model bound into global namespace.
//! - Full `VBScript` error handling constructs: `On Error Resume Next`, `On Error Goto 0`,
//!   and the built-in `Err` object (`Err.Number`, `Err.Description`, `Err.Clear`, `Err.Raise`).

mod ast;
mod builtins;
mod interpreter;
mod lexer;
mod parser;
mod parser_expr;

#[cfg(test)]
mod tests;

pub use ast::Variant;
pub use interpreter::{VBScriptEngine, VbErr};
