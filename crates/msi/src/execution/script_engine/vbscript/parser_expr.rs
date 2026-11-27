//! Precedence-climbing expression parsers for `VBScript`.

use super::ast::{Variant, VbBinaryOp, VbExpr, VbUnaryOp};
use super::lexer::VbTokenKind;
use super::parser::VbParser;
use crate::error::{MsiError, Result};

/// Parses a top-level `VBScript` expression.
///
/// # Arguments
///
/// * `parser` - Active [`VbParser`].
///
/// # Returns
///
/// Parsed [`VbExpr`] AST node.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on malformed expression syntax.
pub(super) fn parse_expression(parser: &mut VbParser) -> Result<VbExpr> {
    parse_logical_or(parser)
}

/// Parses a left-associative binary operator level.
///
/// # Arguments
///
/// * `parser` - Active [`VbParser`].
/// * `map_op` - Maps [`VbTokenKind`] to `Some(VbBinaryOp)` when at this precedence level.
/// * `next_level` - Parser function for the next tighter precedence level.
///
/// # Returns
///
/// Left-associated [`VbExpr`] subtree.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] if any operand fails to parse.
fn parse_binary_chain(
    parser: &mut VbParser,
    map_op: fn(&VbTokenKind) -> Option<VbBinaryOp>,
    next_level: fn(&mut VbParser) -> Result<VbExpr>,
) -> Result<VbExpr> {
    let mut left = next_level(parser)?;
    loop {
        let tok = parser.peek().clone();
        let Some(op) = map_op(&tok.kind) else {
            break;
        };
        parser.advance();
        let right = next_level(parser)?;
        left = VbExpr::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
            line: tok.line,
            col: tok.col,
        };
    }
    Ok(left)
}

/// Parses logical `Or` and `Xor` operators.
///
/// # Arguments
///
/// * `parser` - Active [`VbParser`].
///
/// # Returns
///
/// Parsed [`VbExpr`] AST node.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
fn parse_logical_or(parser: &mut VbParser) -> Result<VbExpr> {
    parse_binary_chain(
        parser,
        |k| match k {
            VbTokenKind::KeywordOr => Some(VbBinaryOp::Or),
            VbTokenKind::KeywordXor => Some(VbBinaryOp::Xor),
            _ => None,
        },
        parse_logical_and,
    )
}

/// Parses logical `And` operator.
///
/// # Arguments
///
/// * `parser` - Active [`VbParser`].
///
/// # Returns
///
/// Parsed [`VbExpr`] AST node.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
fn parse_logical_and(parser: &mut VbParser) -> Result<VbExpr> {
    parse_binary_chain(
        parser,
        |k| match k {
            VbTokenKind::KeywordAnd => Some(VbBinaryOp::And),
            _ => None,
        },
        parse_equality,
    )
}

/// Parses relational equality and comparison operators (`=`, `<>`, `<`, `<=`, `>`, `>=`).
///
/// # Arguments
///
/// * `parser` - Active [`VbParser`].
///
/// # Returns
///
/// Parsed [`VbExpr`] AST node.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
fn parse_equality(parser: &mut VbParser) -> Result<VbExpr> {
    parse_binary_chain(
        parser,
        |k| match k {
            VbTokenKind::Equal => Some(VbBinaryOp::Equal),
            VbTokenKind::NotEqual => Some(VbBinaryOp::NotEqual),
            VbTokenKind::Less => Some(VbBinaryOp::Less),
            VbTokenKind::LessEqual => Some(VbBinaryOp::LessEqual),
            VbTokenKind::Greater => Some(VbBinaryOp::Greater),
            VbTokenKind::GreaterEqual => Some(VbBinaryOp::GreaterEqual),
            _ => None,
        },
        parse_addition,
    )
}

/// Parses addition, subtraction, and string concatenation (`+`, `-`, `&`).
///
/// # Arguments
///
/// * `parser` - Active [`VbParser`].
///
/// # Returns
///
/// Parsed [`VbExpr`] AST node.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
fn parse_addition(parser: &mut VbParser) -> Result<VbExpr> {
    parse_binary_chain(
        parser,
        |k| match k {
            VbTokenKind::Plus => Some(VbBinaryOp::Add),
            VbTokenKind::Minus => Some(VbBinaryOp::Subtract),
            VbTokenKind::Ampersand => Some(VbBinaryOp::Concat),
            _ => None,
        },
        parse_multiplication,
    )
}

/// Parses multiplication, division, integer division, and modulo (`*`, `/`, `Mod`).
///
/// # Arguments
///
/// * `parser` - Active [`VbParser`].
///
/// # Returns
///
/// Parsed [`VbExpr`] AST node.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on malformed RHS operand.
fn parse_multiplication(parser: &mut VbParser) -> Result<VbExpr> {
    parse_binary_chain(
        parser,
        |k| match k {
            VbTokenKind::Star => Some(VbBinaryOp::Multiply),
            VbTokenKind::Slash | VbTokenKind::Backslash => Some(VbBinaryOp::Divide),
            VbTokenKind::KeywordMod => Some(VbBinaryOp::Mod),
            _ => None,
        },
        parse_unary,
    )
}

/// Parses unary prefix operators (`-`, `Not`).
///
/// # Arguments
///
/// * `parser` - Active [`VbParser`].
///
/// # Returns
///
/// Parsed [`VbExpr`] AST node.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on malformed operand.
fn parse_unary(parser: &mut VbParser) -> Result<VbExpr> {
    let tok = parser.peek().clone();
    let op = match tok.kind {
        VbTokenKind::Minus => Some(VbUnaryOp::Negate),
        VbTokenKind::KeywordNot => Some(VbUnaryOp::Not),
        _ => None,
    };
    if let Some(unary_op) = op {
        parser.advance();
        let expr = parse_unary(parser)?;
        Ok(VbExpr::Unary {
            op: unary_op,
            expr: Box::new(expr),
            line: tok.line,
            col: tok.col,
        })
    } else {
        parse_postfix(parser)
    }
}

/// Parses postfix operations (calls and dot member access).
///
/// # Arguments
///
/// * `parser` - Active [`VbParser`].
///
/// # Returns
///
/// Parsed [`VbExpr`] AST node.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on malformed member or call syntax.
pub(super) fn parse_postfix(parser: &mut VbParser) -> Result<VbExpr> {
    let mut expr = parse_primary(parser)?;
    loop {
        let tok = parser.peek().clone();
        match tok.kind {
            VbTokenKind::Dot => {
                parser.advance();
                let next_tok = parser.advance();
                let member = match next_tok.kind {
                    VbTokenKind::Identifier(s) => s,
                    other => {
                        return Err(MsiError::ScriptRuntimeError {
                            line: next_tok.line,
                            col: next_tok.col,
                            message: format!("Expected member name after '.', found {other:?}"),
                        });
                    }
                };
                expr = VbExpr::MemberAccess {
                    object: Box::new(expr),
                    member,
                    line: tok.line,
                    col: tok.col,
                };
            }
            VbTokenKind::LeftParen => {
                parser.advance();
                let mut arguments = Vec::new();
                if parser.peek().kind != VbTokenKind::RightParen {
                    loop {
                        arguments.push(parse_expression(parser)?);
                        if !parser.match_token(&VbTokenKind::Comma) {
                            break;
                        }
                    }
                }
                parser.expect(&VbTokenKind::RightParen, "')' closing argument list")?;
                expr = VbExpr::Call {
                    callee: Box::new(expr),
                    arguments,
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
/// # Arguments
///
/// * `parser` - Active [`VbParser`].
///
/// # Returns
///
/// Parsed [`VbExpr`] AST node.
///
/// # Errors
///
/// Returns [`MsiError::ScriptRuntimeError`] on unexpected token.
fn parse_primary(parser: &mut VbParser) -> Result<VbExpr> {
    let tok = parser.advance();
    match tok.kind {
        VbTokenKind::Integer(n) => Ok(VbExpr::Literal(Variant::Integer(n), tok.line, tok.col)),
        VbTokenKind::StringLiteral(s) => Ok(VbExpr::Literal(Variant::String(s), tok.line, tok.col)),
        VbTokenKind::KeywordTrue => Ok(VbExpr::Literal(Variant::Boolean(true), tok.line, tok.col)),
        VbTokenKind::KeywordFalse => {
            Ok(VbExpr::Literal(Variant::Boolean(false), tok.line, tok.col))
        }
        VbTokenKind::KeywordEmpty | VbTokenKind::KeywordNothing => {
            Ok(VbExpr::Literal(Variant::Empty, tok.line, tok.col))
        }
        VbTokenKind::KeywordNull => Ok(VbExpr::Literal(Variant::Null, tok.line, tok.col)),
        VbTokenKind::Identifier(id) => Ok(VbExpr::Identifier(id, tok.line, tok.col)),
        VbTokenKind::LeftParen => {
            let expr = parse_expression(parser)?;
            parser.expect(&VbTokenKind::RightParen, "')' closing parenthesis")?;
            Ok(expr)
        }
        _ => Err(MsiError::ScriptRuntimeError {
            line: tok.line,
            col: tok.col,
            message: format!("Unexpected token in VBScript expression: {:?}", tok.kind),
        }),
    }
}
