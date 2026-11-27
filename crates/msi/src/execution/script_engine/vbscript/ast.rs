//! Abstract syntax tree (`VbExpr`, `VbStmt`, operators) and COM `Variant` types for `VBScript`.

/// COM `Variant` representation for `VBScript` data types.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Variant {
    /// Uninitialized variant (`Empty`).
    #[default]
    Empty,
    /// Explicit null value (`Null`).
    Null,
    /// 64-bit signed integer.
    Integer(i64),
    /// String text value.
    String(String),
    /// Boolean flag (`True` or `False`).
    Boolean(bool),
    /// COM Automation Object identifier (e.g. `"Session"`, `"Err"`).
    Object(String),
}

impl Variant {
    /// Evaluates whether the variant is truthy in a boolean condition.
    ///
    /// # Returns
    ///
    /// `false` for `Empty`, `Null`, `False`, `0`, `""`, or `"0"`; `true` for all other [`Variant`] values.
    #[must_use]
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Empty | Self::Null => false,
            Self::Boolean(b) => *b,
            Self::Integer(i) => *i != 0,
            Self::String(s) => !s.is_empty() && s != "0",
            Self::Object(_) => true,
        }
    }

    /// Converts the variant to an integer.
    ///
    /// # Returns
    ///
    /// `VBScript` `CLng` integer coercion (`-1` for `True`, `0` for `False`/`Empty`/`Null`/`Object`, or parsed `i64`).
    #[must_use]
    pub fn to_integer(&self) -> i64 {
        match self {
            Self::Boolean(b) => {
                if *b {
                    -1
                } else {
                    0
                }
            }
            Self::Integer(i) => *i,
            Self::String(s) => s.trim().parse::<i64>().unwrap_or(0),
            Self::Empty | Self::Null | Self::Object(_) => 0,
        }
    }

    /// Converts the variant to a string representation.
    ///
    /// # Returns
    ///
    /// `VBScript` `CStr` string coercion (`""` for `Empty`, `"Null"`, `"True"`/`"False"`, decimal integer, or `[object ...]`).
    #[must_use]
    pub fn to_string_value(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Null => "Null".to_string(),
            Self::Boolean(b) => {
                if *b {
                    "True".to_string()
                } else {
                    "False".to_string()
                }
            }
            Self::Integer(i) => i.to_string(),
            Self::String(s) => s.clone(),
            Self::Object(name) => format!("[object {name}]"),
        }
    }
}

/// Binary operator for `VBScript`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VbBinaryOp {
    /// Add `+`.
    Add,
    /// Subtract `-`.
    Subtract,
    /// Multiply `*`.
    Multiply,
    /// Divide `/`.
    Divide,
    /// Modulo `Mod`.
    Mod,
    /// Concatenation `&`.
    Concat,
    /// Equal `=`.
    Equal,
    /// Not equal `<>`.
    NotEqual,
    /// Less `<`.
    Less,
    /// Less or equal `<=`.
    LessEqual,
    /// Greater `>`.
    Greater,
    /// Greater or equal `>=`.
    GreaterEqual,
    /// Logical `And`.
    And,
    /// Logical `Or`.
    Or,
    /// Logical `Xor`.
    Xor,
}

/// Unary operator for `VBScript`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VbUnaryOp {
    /// Negation `-`.
    Negate,
    /// Logical `Not`.
    Not,
}

/// Expression node for `VBScript`.
#[derive(Debug, Clone)]
pub(super) enum VbExpr {
    /// Literal variant.
    Literal(Variant, usize, usize),
    /// Identifier name.
    Identifier(String, usize, usize),
    /// Member access `object.member`.
    MemberAccess {
        /// Target object expression.
        object: Box<Self>,
        /// Member name.
        member: String,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// Function or method invocation.
    Call {
        /// Callee expression.
        callee: Box<Self>,
        /// Arguments.
        arguments: Vec<Self>,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// Unary operation.
    Unary {
        /// Operator.
        op: VbUnaryOp,
        /// Operand expression.
        expr: Box<Self>,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// Binary operation.
    Binary {
        /// Operator.
        op: VbBinaryOp,
        /// Left operand.
        left: Box<Self>,
        /// Right operand.
        right: Box<Self>,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
}

/// Statement node for `VBScript`.
#[derive(Debug, Clone)]
pub(super) enum VbStmt {
    /// Variable declaration `Dim x, y`.
    Dim(Vec<String>, usize, usize),
    /// Assignment `target = value`.
    Assign {
        /// Target expression.
        target: VbExpr,
        /// Value expression.
        value: VbExpr,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// Invocation statement `Call expr`.
    Call(VbExpr),
    /// If conditional statement.
    If {
        /// Condition expression.
        condition: VbExpr,
        /// Then branch statements.
        then_branch: Vec<Self>,
        /// `ElseIf` branches list.
        elseif_branches: Vec<(VbExpr, Vec<Self>)>,
        /// Optional else branch statements.
        else_branch: Option<Vec<Self>>,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// While-Wend loop.
    While {
        /// Loop condition.
        condition: VbExpr,
        /// Loop body.
        body: Vec<Self>,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// For-Next loop.
    For {
        /// Variable name.
        var_name: String,
        /// Start expression.
        start: VbExpr,
        /// End expression.
        end: VbExpr,
        /// Optional step expression.
        step: Option<VbExpr>,
        /// Loop body.
        body: Vec<Self>,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// Subroutine declaration `Sub Name(...)`.
    SubDecl {
        /// Subroutine name.
        name: String,
        /// Parameter names.
        parameters: Vec<String>,
        /// Body statements.
        body: Vec<Self>,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// Function declaration `Function Name(...)`.
    FunctionDecl {
        /// Function name.
        name: String,
        /// Parameter names.
        parameters: Vec<String>,
        /// Body statements.
        body: Vec<Self>,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// `On Error Resume Next`.
    OnErrorResumeNext {
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// `On Error Goto 0`.
    OnErrorGotoZero {
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// `Exit Sub`.
    ExitSub,
    /// `Exit Function`.
    ExitFunction,
}
