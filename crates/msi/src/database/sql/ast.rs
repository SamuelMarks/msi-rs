//! Abstract Syntax Tree (AST) definitions for Windows Installer SQL dialect.

use crate::database::tables::domain::validate_msi_identifier;
use crate::error::{MsiError, Result};
use std::fmt;
use std::str::FromStr;

/// Maximum byte/character length for an MSI table or column schema identifier.
pub const MAX_SCHEMA_IDENTIFIER_LEN: usize = 64;

/// A validated strong type representing a table name in MSI SQL and schema catalogs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TableName(pub String);

impl TableName {
    /// Parses and validates an MSI [`TableName`] (`[A-Za-z_][A-Za-z0-9_.]*`, `1..=64` chars).
    ///
    /// # Arguments
    ///
    /// * `name` - Candidate table identifier.
    ///
    /// # Returns
    ///
    /// Validated [`TableName`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `name` violates MSI schema identifier rules.
    pub fn parse(name: &str) -> Result<Self> {
        validate_msi_identifier(name, MAX_SCHEMA_IDENTIFIER_LEN, "TableName")?;
        Ok(Self(name.to_string()))
    }

    /// Returns the string representation.
    ///
    /// # Returns
    ///
    /// The string representation of the table name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for TableName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TableName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for TableName {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

/// A validated strong type representing a column name in MSI SQL and schema catalogs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ColumnName(pub String);

impl ColumnName {
    /// Parses and validates an MSI [`ColumnName`] (`[A-Za-z_][A-Za-z0-9_.]*`, `1..=64` chars).
    ///
    /// # Arguments
    ///
    /// * `name` - Candidate column identifier.
    ///
    /// # Returns
    ///
    /// Validated [`ColumnName`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `name` violates MSI schema identifier rules.
    pub fn parse(name: &str) -> Result<Self> {
        validate_msi_identifier(name, MAX_SCHEMA_IDENTIFIER_LEN, "ColumnName")?;
        Ok(Self(name.to_string()))
    }

    /// Returns the string representation.
    ///
    /// # Returns
    ///
    /// The string representation of the column name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for ColumnName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ColumnName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for ColumnName {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

/// A binary comparison or matching operator in a SQL `WHERE` clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    /// Equal (`=`)
    Equal,
    /// Not equal (`!=` or `<>`)
    NotEqual,
    /// Less than (`<`)
    LessThan,
    /// Greater than (`>`)
    GreaterThan,
    /// Less than or equal (`<=`)
    LessOrEqual,
    /// Greater than or equal (`>=`)
    GreaterOrEqual,
    /// Pattern matching (`LIKE`)
    Like,
    /// Bitwise AND or substring containment (`><` or `&`)
    BitwiseAnd,
}

/// A boolean expression inside a `WHERE` filter clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expression {
    /// Binary comparison: `<column> <op> <literal>`
    Comparison {
        /// Column name or expression.
        column: ColumnName,
        /// Comparison operator.
        op: BinaryOp,
        /// Literal value, positional parameter, or column reference.
        value: SqlValue,
    },
    /// Null check: `<column> IS NULL` or `<column> IS NOT NULL`
    IsNull {
        /// Column name.
        column: ColumnName,
        /// True if negated (`IS NOT NULL`).
        negated: bool,
    },
    /// Logical AND of two expressions.
    And(Box<Self>, Box<Self>),
    /// Logical OR of two expressions.
    Or(Box<Self>, Box<Self>),
    /// Logical NOT of an expression.
    Not(Box<Self>),
}

/// A literal value, parameter placeholder, or column reference in a SQL statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SqlValue {
    /// String literal `'text'`
    String(String),
    /// Integer literal `123`
    Integer(i32),
    /// Positional parameter placeholder `?`
    Parameter,
    /// Explicit NULL literal
    Null,
    /// Column reference for joins and column comparisons
    Column(ColumnName),
}

/// Order direction for sorting in `ORDER BY`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrderDirection {
    /// Ascending sort (`ASC`).
    #[default]
    Ascending,
    /// Descending sort (`DESC`).
    Descending,
}

/// A column sorting term in `ORDER BY`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderByTerm {
    /// Column name to sort on.
    pub column: ColumnName,
    /// Direction of sort.
    pub direction: OrderDirection,
}

/// SQL column type tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlType {
    /// Variable or fixed character string.
    String,
    /// 16-bit short integer.
    Short,
    /// 32-bit long integer.
    Long,
    /// Binary stream object.
    Stream,
}

/// Column type definition in a `CREATE TABLE` or `ALTER TABLE` statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlColumnDef {
    /// Column name.
    pub name: ColumnName,
    /// Data type.
    pub data_type: SqlType,
    /// Character length for `CHAR` or `VARCHAR` types.
    pub length: u8,
    /// True if column is non-nullable (`NOT NULL`).
    pub not_null: bool,
    /// True if column is marked `PRIMARY KEY`.
    pub primary_key: bool,
    /// True if column contains localizable strings (`LOCALIZABLE`).
    pub localizable: bool,
}

/// Top-level parsed Windows Installer SQL statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Statement {
    /// `SELECT [DISTINCT] <columns> FROM <table> [WHERE <expr>] [ORDER BY <order>]`
    Select {
        /// True if `DISTINCT` keyword specified.
        distinct: bool,
        /// List of projected column names or empty for wildcard `*`.
        columns: Vec<ColumnName>,
        /// Primary table name.
        table: TableName,
        /// Optional join tables (inner join).
        joins: Vec<TableName>,
        /// Optional filter expression.
        where_clause: Option<Expression>,
        /// Optional sorting terms.
        order_by: Vec<OrderByTerm>,
    },
    /// `INSERT INTO <table> [(<columns>)] VALUES (<values>)`
    Insert {
        /// Target table name.
        table: TableName,
        /// Optional explicit column names list.
        columns: Option<Vec<ColumnName>>,
        /// Values to insert.
        values: Vec<SqlValue>,
    },
    /// `UPDATE <table> SET <col> = <val> [, ...] [WHERE <expr>]`
    Update {
        /// Target table name.
        table: TableName,
        /// Assignments mapping column name to new value.
        assignments: Vec<(ColumnName, SqlValue)>,
        /// Optional filter expression.
        where_clause: Option<Expression>,
    },
    /// `DELETE FROM <table> [WHERE <expr>]`
    Delete {
        /// Target table name.
        table: TableName,
        /// Optional filter expression.
        where_clause: Option<Expression>,
    },
    /// `CREATE TABLE <table> (<column_defs>)`
    CreateTable {
        /// New table name.
        table: TableName,
        /// Column definitions.
        columns: Vec<SqlColumnDef>,
    },
    /// `ALTER TABLE <table> ADD <column_def> [HOLD]`
    AlterTable {
        /// Target table name.
        table: TableName,
        /// Optional new column definition to add.
        column: Option<SqlColumnDef>,
        /// True if `HOLD` keyword specified.
        hold: bool,
        /// True if `FREE` keyword specified.
        free: bool,
    },
    /// `DROP TABLE <table>`
    DropTable {
        /// Table name to drop.
        table: TableName,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_table_and_column_names() -> Result<()> {
        let table = TableName::parse("_Tables")?;
        crate::check_eq!(table.as_str(), "_Tables");
        crate::check_eq!(table.as_ref(), "_Tables");
        crate::check_eq!(table.to_string(), "_Tables");
        let parsed_tbl: TableName = "Component".parse()?;
        crate::check_eq!(parsed_tbl, TableName("Component".to_string()));
        crate::check!(TableName::parse("").is_err());
        crate::check!(TableName::parse("9Bad").is_err());

        let col = ColumnName::parse("Component_")?;
        crate::check_eq!(col.as_str(), "Component_");
        crate::check_eq!(col.as_ref(), "Component_");
        crate::check_eq!(col.to_string(), "Component_");
        let parsed_col: ColumnName = "KeyPath".parse()?;
        crate::check_eq!(parsed_col, ColumnName("KeyPath".to_string()));
        crate::check!(ColumnName::parse("").is_err());
        crate::check!(ColumnName::parse("Bad Col").is_err());
        Ok(())
    }

    #[test]
    fn test_order_direction_default() {
        let default_dir = OrderDirection::default();
        assert_eq!(default_dir, OrderDirection::Ascending);
    }

    #[test]
    fn test_enums_debug_clone_eq() {
        let op = BinaryOp::Equal;
        let op2 = op;
        assert_eq!(op, op2);
        assert_eq!(format!("{op:?}"), "Equal");

        let val = SqlValue::Integer(42);
        let val2 = val.clone();
        assert_eq!(val, val2);
        assert_eq!(format!("{val:?}"), "Integer(42)");

        let expr = Expression::IsNull {
            column: ColumnName("C".to_string()),
            negated: true,
        };
        let expr2 = expr.clone();
        assert_eq!(expr, expr2);

        let ty = SqlType::String;
        let ty2 = ty;
        assert_eq!(ty, ty2);

        let col_def = SqlColumnDef {
            name: ColumnName("C".to_string()),
            data_type: SqlType::String,
            length: 255,
            not_null: true,
            primary_key: false,
            localizable: true,
        };
        let col_def2 = col_def.clone();
        assert_eq!(col_def, col_def2);

        let stmt = Statement::DropTable {
            table: TableName("T".to_string()),
        };
        let stmt2 = stmt.clone();
        assert_eq!(stmt, stmt2);
    }
}
