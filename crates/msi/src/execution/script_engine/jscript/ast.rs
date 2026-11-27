//! Abstract syntax tree (`Expr`, `Stmt`, operators) and runtime `JsValue` types for `JScript`.

use std::collections::HashMap;

/// Representation of values in the `JScript` execution environment.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum JsValue {
    /// JavaScript `undefined` value.
    #[default]
    Undefined,
    /// JavaScript `null` value.
    Null,
    /// Boolean value (`true` or `false`).
    Boolean(bool),
    /// Number value (64-bit float).
    Number(f64),
    /// String primitive value.
    String(String),
    /// Object value mapping string keys to values.
    Object(HashMap<String, Self>),
    /// Special sentinel representing the `Session` object.
    SessionObject,
    /// Special sentinel representing the `Session.Database` object.
    DatabaseObject,
    /// Special sentinel representing the `Math` built-in object.
    MathObject,
}

impl JsValue {
    /// Determines whether the value is truthy according to `JavaScript` semantics.
    ///
    /// # Returns
    ///
    /// `false` for `Undefined`, `Null`, `false`, `0.0`, `NaN`, or `""`; `true` for all other values.
    #[must_use]
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Boolean(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            Self::Object(_) | Self::SessionObject | Self::DatabaseObject | Self::MathObject => true,
        }
    }

    /// Converts the `JavaScript` value to a string representation.
    ///
    /// # Returns
    ///
    /// `JScript` `ToString` coercion (e.g. `"undefined"`, `"null"`, formatted number, or `[object ...]`).
    #[must_use]
    pub fn to_string_value(&self) -> String {
        match self {
            Self::Undefined => "undefined".to_string(),
            Self::Null => "null".to_string(),
            Self::Boolean(b) => b.to_string(),
            Self::Number(n) => {
                if n.is_finite() && n.fract() == 0.0 {
                    format!("{n:.0}")
                } else {
                    n.to_string()
                }
            }
            Self::String(s) => s.clone(),
            Self::Object(_) => "[object Object]".to_string(),
            Self::SessionObject => "[object Session]".to_string(),
            Self::DatabaseObject => "[object Database]".to_string(),
            Self::MathObject => "[object Math]".to_string(),
        }
    }

    /// Converts the `JavaScript` value to a number.
    ///
    /// # Returns
    ///
    /// `JScript` `ToNumber` `f64` coercion (`0.0` for `Null`/`false`, `1.0` for `true`, parsed float, or `f64::NAN`).
    #[must_use]
    pub fn to_number(&self) -> f64 {
        match self {
            Self::Undefined => f64::NAN,
            Self::Null => 0.0,
            Self::Boolean(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Number(n) => *n,
            Self::String(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
            Self::Object(_) | Self::SessionObject | Self::DatabaseObject | Self::MathObject => {
                f64::NAN
            }
        }
    }
}

/// Binary operation operators supported in expressions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BinaryOp {
    /// Addition operator `+`.
    Add,
    /// Subtraction operator `-`.
    Subtract,
    /// Multiplication operator `*`.
    Multiply,
    /// Division operator `/`.
    Divide,
    /// Modulo operator `%`.
    Modulo,
    /// Equality operator `==`.
    Equal,
    /// Inequality operator `!=`.
    NotEqual,
    /// Strict equality operator `===`.
    StrictEqual,
    /// Strict inequality operator `!==`.
    StrictNotEqual,
    /// Less than operator `<`.
    Less,
    /// Less than or equal operator `<=`.
    LessEqual,
    /// Greater than operator `>`.
    Greater,
    /// Greater than or equal operator `>=`.
    GreaterEqual,
    /// Logical AND operator `&&`.
    And,
    /// Logical OR operator `||`.
    Or,
}

/// Unary operators supported in expressions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UnaryOp {
    /// Numeric negation `-`.
    Negate,
    /// Logical NOT `!`.
    Not,
    /// Pre-increment `++x`.
    PreIncrement,
    /// Pre-decrement `--x`.
    PreDecrement,
    /// Post-increment `x++`.
    PostIncrement,
    /// Post-decrement `x--`.
    PostDecrement,
}

/// AST expression node.
#[derive(Debug, Clone)]
pub(super) enum Expr {
    /// Literal constant value.
    Literal(JsValue, usize, usize),
    /// Identifier lookup.
    Identifier(String, usize, usize),
    /// Dot member access (`object.property`).
    MemberAccess {
        /// Target object.
        object: Box<Self>,
        /// Property identifier name.
        property: String,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// Index bracket access (`object[index]`).
    IndexAccess {
        /// Target object.
        object: Box<Self>,
        /// Key index expression.
        index: Box<Self>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// Function or method invocation.
    Call {
        /// Callee expression.
        callee: Box<Self>,
        /// Argument expressions.
        arguments: Vec<Self>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// Unary operation.
    Unary {
        /// Operator.
        op: UnaryOp,
        /// Operand expression.
        expr: Box<Self>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// Binary operation.
    Binary {
        /// Operator.
        op: BinaryOp,
        /// Left operand.
        left: Box<Self>,
        /// Right operand.
        right: Box<Self>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// Assignment expression.
    Assign {
        /// Target assignment target.
        target: Box<Self>,
        /// Assigned value expression.
        value: Box<Self>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// Ternary conditional expression (`cond ? true_expr : false_expr`).
    Ternary {
        /// Condition expression.
        condition: Box<Self>,
        /// Expression evaluated if truthy.
        true_expr: Box<Self>,
        /// Expression evaluated if falsy.
        false_expr: Box<Self>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
}

/// AST statement node.
#[derive(Debug, Clone)]
pub(super) enum Stmt {
    /// Variable declaration (`var x = 1;`).
    VarDecl {
        /// Variable name.
        name: String,
        /// Optional initializer expression.
        init: Option<Expr>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// Expression statement.
    Expr(Expr),
    /// Statement block `{ ... }`.
    Block(Vec<Self>),
    /// If-else conditional statement.
    If {
        /// Condition expression.
        condition: Expr,
        /// Then branch statement.
        then_branch: Box<Self>,
        /// Optional else branch statement.
        else_branch: Option<Box<Self>>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// While loop statement.
    While {
        /// Condition expression.
        condition: Expr,
        /// Loop body statement.
        body: Box<Self>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// For loop statement.
    For {
        /// Optional initialization statement.
        init: Option<Box<Self>>,
        /// Optional condition expression.
        condition: Option<Expr>,
        /// Optional step expression.
        step: Option<Expr>,
        /// Loop body statement.
        body: Box<Self>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// Function declaration statement.
    FunctionDecl {
        /// Function name.
        name: String,
        /// Parameter identifier list.
        parameters: Vec<String>,
        /// Function body statements.
        body: Vec<Self>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
    /// Return statement.
    Return {
        /// Optional returned expression.
        value: Option<Expr>,
        /// 1-based line number.
        line: usize,
        /// 1-based column number.
        col: usize,
    },
}

/// Evaluates non-short-circuiting arithmetic and comparison binary operators.
///
/// # Arguments
///
/// * `op` - Eager [`BinaryOp`] variant.
/// * `l_val` - Evaluated left [`JsValue`].
/// * `r_val` - Evaluated right [`JsValue`].
///
/// # Returns
///
/// Resulting [`JsValue`].
pub(super) fn eval_eager_binary(op: BinaryOp, l_val: &JsValue, r_val: &JsValue) -> JsValue {
    match op {
        BinaryOp::Add => {
            if matches!(l_val, JsValue::String(_)) || matches!(r_val, JsValue::String(_)) {
                JsValue::String(format!(
                    "{}{}",
                    l_val.to_string_value(),
                    r_val.to_string_value()
                ))
            } else {
                JsValue::Number(l_val.to_number() + r_val.to_number())
            }
        }
        BinaryOp::Subtract => JsValue::Number(l_val.to_number() - r_val.to_number()),
        BinaryOp::Multiply => JsValue::Number(l_val.to_number() * r_val.to_number()),
        BinaryOp::Divide => JsValue::Number(l_val.to_number() / r_val.to_number()),
        BinaryOp::Modulo => JsValue::Number(l_val.to_number() % r_val.to_number()),
        BinaryOp::Equal | BinaryOp::StrictEqual => {
            JsValue::Boolean(l_val.to_string_value() == r_val.to_string_value())
        }
        BinaryOp::NotEqual | BinaryOp::StrictNotEqual => {
            JsValue::Boolean(l_val.to_string_value() != r_val.to_string_value())
        }
        BinaryOp::Less => JsValue::Boolean(l_val.to_number() < r_val.to_number()),
        BinaryOp::LessEqual => JsValue::Boolean(l_val.to_number() <= r_val.to_number()),
        BinaryOp::Greater => JsValue::Boolean(l_val.to_number() > r_val.to_number()),
        _ => JsValue::Boolean(l_val.to_number() >= r_val.to_number()),
    }
}
