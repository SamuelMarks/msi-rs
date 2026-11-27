//! SQL statement execution engine querying and mutating a [`LinkedDatabase`].

use crate::database::column::{ColumnDef, DataType};
use crate::database::sql::ast::{
    BinaryOp, Expression, OrderByTerm, OrderDirection, SqlColumnDef, SqlType, SqlValue, Statement,
};
use crate::database::sql::lexer::Lexer;
use crate::database::sql::parser::Parser;
use crate::database::tables::record::{FieldValue, Record};
use crate::database::{Database, LinkedDatabase, PrimaryKey, TableSchema};
use crate::error::{MsiError, Result};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// Result of executing a SQL statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryResult {
    /// Select query returning projected column names and matching records.
    Select {
        /// Projected column names.
        columns: Vec<String>,
        /// Matching records.
        rows: Vec<Record>,
    },
    /// Data modification query returning number of affected rows.
    Modified(usize),
    /// Schema definition query (e.g. `CREATE TABLE`, `DROP TABLE`).
    SchemaChanged,
}

impl QueryResult {
    /// Consumes this query result and returns the selected rows, or an empty vector for non-`SELECT` results.
    ///
    /// # Returns
    ///
    /// Vector of matching [`Record`] rows if `Self::Select`, or an empty `Vec` otherwise.
    #[must_use]
    pub fn into_rows(self) -> Vec<Record> {
        match self {
            Self::Select { rows, .. } => rows,
            Self::Modified(_) | Self::SchemaChanged => Vec::new(),
        }
    }
}

/// Executes a read-only `SELECT` SQL query against an immutable [`LinkedDatabase`] reference.
///
/// # Arguments
///
/// * `db` - Target database to query.
/// * `sql` - Raw `SELECT` SQL query text.
/// * `params` - Optional positional parameter bindings for `?` placeholders.
///
/// # Returns
///
/// [`QueryResult::Select`] containing projected columns and matching records.
///
/// # Errors
///
/// Returns [`crate::MsiError::Sql`] if the statement is not a `SELECT` query, or on syntax/schema errors.
pub fn execute_select_sql(
    db: &LinkedDatabase,
    sql: &str,
    params: &[FieldValue],
) -> Result<QueryResult> {
    let mut lexer = Lexer::new(sql);
    let tokens = lexer.tokenize()?;
    let mut parser = Parser::new(tokens);
    let stmt = parser.parse()?;

    match &stmt {
        Statement::Select {
            distinct,
            columns,
            table,
            joins,
            where_clause,
            order_by,
        } => execute_select_query(
            db,
            *distinct,
            columns,
            table,
            joins,
            where_clause.as_ref(),
            order_by,
            params,
        ),
        _ => Err(MsiError::Sql {
            message: "execute_select_sql only supports SELECT statements".to_string(),
        }),
    }
}

/// Synthesizes virtual `_Columns` catalog rows across all non-system tables in `db`.
///
/// # Arguments
///
/// * `db` - Database whose table schemas are enumerated.
///
/// # Returns
///
/// Vector of `_Columns` [`Record`] rows sorted by table name and 1-based column ordinal.
fn synthesize_columns_rows(db: &LinkedDatabase) -> Vec<Record> {
    let mut names: Vec<&str> = db
        .catalog
        .table_names()
        .into_iter()
        .filter(|n| !n.starts_with('_'))
        .collect();
    names.sort_unstable();
    let mut out = Vec::new();
    for t_name in names {
        for (idx, col) in db
            .catalog
            .get_table(t_name)
            .map(|s| s.columns.as_slice())
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            let mut type_bits: u16 = match col.data_type {
                DataType::String { max_len } => 0x0D00 | u16::from(max_len),
                DataType::Short => 0x0502,
                DataType::Long => 0x0504,
                DataType::Stream => 0x0900,
            };
            if col.nullable {
                type_bits |= 0x1000;
            }
            if col.primary_key {
                type_bits |= 0x2000;
            }
            if col.localizable {
                type_bits |= 0x0200;
            }
            let col_num = i16::try_from(idx.saturating_add(1)).unwrap_or(i16::MAX);
            let col_type = i16::from_ne_bytes(type_bits.to_ne_bytes());
            out.push(Record::with_fields(vec![
                FieldValue::String(t_name.to_string()),
                FieldValue::Short(col_num),
                FieldValue::String(col.name.clone()),
                FieldValue::Short(col_type),
            ]));
        }
    }
    out
}

/// Synthesizes virtual rows for `_Tables`, `_Columns`, `_Streams`, and `_Storages` when not explicitly overridden in `db.tables`.
///
/// # Arguments
///
/// * `db` - Database containing user tables, catalog schemas, and embedded streams/storages.
/// * `table_name` - Target table name to fetch or synthesize.
///
/// # Returns
///
/// Vector of [`Record`] rows belonging to `table_name`.
fn get_or_synthesize_table_rows(db: &LinkedDatabase, table_name: &str) -> Vec<Record> {
    if table_name != "_Streams" && table_name != "_Storages" {
        if let Some(rows) = db.tables.get(table_name).filter(|rows| {
            !rows.is_empty() || (table_name != "_Tables" && table_name != "_Columns")
        }) {
            return rows.clone();
        }
    }
    if table_name == "_Tables" {
        let mut names: Vec<&str> = db
            .catalog
            .table_names()
            .into_iter()
            .filter(|n| !n.starts_with('_'))
            .collect();
        names.sort_unstable();
        return names
            .into_iter()
            .map(|n| Record::with_fields(vec![FieldValue::String(n.to_string())]))
            .collect();
    }
    if table_name == "_Columns" {
        return synthesize_columns_rows(db);
    }
    if table_name == "_Streams" {
        let mut names: Vec<&String> = db.embedded_cabinets.keys().collect();
        names.sort_unstable();
        let mut out = Vec::new();
        for name in names {
            let bytes = db.embedded_cabinets.get(name).cloned().unwrap_or_default();
            let mut rec = Record::with_fields(vec![
                FieldValue::String(name.clone()),
                FieldValue::String(name.clone()),
            ]);
            rec.set_stream_bytes(1, bytes);
            out.push(rec);
        }
        return out;
    }
    if table_name == "_Storages" {
        let mut names: Vec<&String> = db.embedded_storages.keys().collect();
        names.sort_unstable();
        let mut out = Vec::new();
        for name in names {
            let bytes = db.embedded_storages.get(name).cloned().unwrap_or_default();
            let mut rec = Record::with_fields(vec![
                FieldValue::String(name.clone()),
                FieldValue::String(name.clone()),
            ]);
            rec.set_stream_bytes(1, bytes);
            out.push(rec);
        }
        return out;
    }
    Vec::new()
}

/// Resolves a table schema from `db.catalog` or synthesizes virtual system schemas (`_TransformView`, `_Streams`, `_Storages`).
fn resolve_or_synthesize_schema(db: &LinkedDatabase, table_name: &str) -> Result<TableSchema> {
    if let Some(s) = db.catalog.get_table(table_name) {
        return Ok(s.clone());
    }
    match table_name {
        "_TransformView" => Ok(transform_view_schema()),
        "_Streams" => Ok(crate::database::tables::core::streams_schema()),
        "_Storages" => Ok(crate::database::tables::core::storages_schema()),
        _ => Err(MsiError::Sql {
            message: format!("table '{table_name}' does not exist in database"),
        }),
    }
}

/// Synthesizes the `_TransformView` system table schema.
pub(crate) fn transform_view_schema() -> TableSchema {
    TableSchema::new("_TransformView")
        .with_column(ColumnDef::new("Table", DataType::String { max_len: 64 }).primary_key())
        .with_column(ColumnDef::new("Column", DataType::String { max_len: 64 }).primary_key())
        .with_column(
            ColumnDef::new("Row", DataType::String { max_len: 0 })
                .nullable()
                .primary_key(),
        )
        .with_column(ColumnDef::new("Data", DataType::String { max_len: 0 }).nullable())
        .with_column(ColumnDef::new("Current", DataType::String { max_len: 0 }).nullable())
}

/// Collects column-to-literal equality predicates from a conjunctive `WHERE` expression.
fn collect_conjunctive_equalities<'a>(
    expr: &'a Expression,
    out: &mut Vec<(&'a str, &'a SqlValue)>,
) {
    match expr {
        Expression::Comparison {
            column,
            op: BinaryOp::Equal,
            value,
        } => out.push((column.as_str(), value)),
        Expression::And(left, right) => {
            collect_conjunctive_equalities(left, out);
            collect_conjunctive_equalities(right, out);
        }
        _ => {}
    }
}

/// Converts a literal [`SqlValue`] into a typed [`FieldValue`] matching `col.data_type` for primary-key index probing.
fn sql_literal_to_pk_field(val: &SqlValue, col: &ColumnDef) -> Option<FieldValue> {
    match (val, col.data_type) {
        (SqlValue::String(s), DataType::String { .. }) => Some(FieldValue::String(s.clone())),
        (SqlValue::Integer(n), DataType::Short) => i16::try_from(*n).ok().map(FieldValue::Short),
        (SqlValue::Integer(n), DataType::Long) => Some(FieldValue::Long(*n)),
        _ => None,
    }
}

/// Attempts to extract a full composite [`PrimaryKey`] from conjunctive `WHERE` literal equalities.
fn try_extract_pk_probe(schema: &TableSchema, expr: &Expression) -> Option<PrimaryKey> {
    let pk_cols: Vec<&ColumnDef> = schema.columns.iter().filter(|c| c.primary_key).collect();
    if pk_cols.is_empty() {
        return None;
    }
    let mut eqs = Vec::new();
    collect_conjunctive_equalities(expr, &mut eqs);
    let mut key = Vec::with_capacity(pk_cols.len());
    for pk_col in pk_cols {
        let matched = eqs.iter().find_map(|&(col_ref, sql_val)| {
            let bare = col_ref.rsplit_once('.').map_or(col_ref, |(_, c)| c);
            bare.eq_ignore_ascii_case(&pk_col.name)
                .then(|| sql_literal_to_pk_field(sql_val, pk_col))
                .flatten()
        })?;
        key.push(matched);
    }
    Some(key)
}

/// Finds a join equality mapping a prior-table column index to `join_schema`'s single primary-key column.
fn try_find_equi_join_on_pk(
    prior_schemas: &[&TableSchema],
    join_schema: &TableSchema,
    expr: &Expression,
) -> Option<usize> {
    let pk_cols: Vec<&ColumnDef> = join_schema
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .collect();
    let [pk_col] = pk_cols.as_slice() else {
        return None;
    };
    let pk_name = &pk_col.name;
    let matches_join_pk = |col_str: &str| -> bool {
        if let Some((tbl, col)) = col_str.split_once('.') {
            tbl.eq_ignore_ascii_case(&join_schema.name) && col.eq_ignore_ascii_case(pk_name)
        } else {
            col_str.eq_ignore_ascii_case(pk_name)
                && !prior_schemas.iter().any(|s| {
                    s.columns
                        .iter()
                        .any(|c| c.name.eq_ignore_ascii_case(pk_name))
                })
        }
    };
    let mut eqs = Vec::new();
    collect_conjunctive_equalities(expr, &mut eqs);
    for (left_col, rhs) in eqs {
        if let SqlValue::Column(right_col) = rhs {
            if matches_join_pk(right_col.as_str()) {
                if let Ok(idx) = find_column_index(prior_schemas, left_col) {
                    return Some(idx);
                }
            }
            if matches_join_pk(left_col) {
                if let Ok(idx) = find_column_index(prior_schemas, right_col.as_str()) {
                    return Some(idx);
                }
            }
        }
    }
    None
}

/// Appends fields and attached stream buffers from `r` onto `existing`.
fn append_joined_record(existing: &Record, r: &Record) -> Record {
    let base_len = existing.len();
    let mut combined = existing.clone();
    for (r_idx, field) in r.fields().iter().enumerate() {
        combined.push(field.clone());
        if let Some(stream_bytes) = r.get_stream_bytes(r_idx) {
            combined.set_stream_bytes(base_len.saturating_add(r_idx), stream_bytes.to_vec());
        }
    }
    combined
}

/// Executes equi-joins or Cartesian joins across secondary `FROM` tables.
///
/// # Arguments
///
/// * `db` - Source database supplying joined table rows.
/// * `schemas` - Ordered slice of `[primary_schema, join_schemas...]`.
/// * `initial_rows` - Candidate rows produced for the primary table.
/// * `where_clause` - Optional `WHERE` filter inspected for primary-key equi-join predicates.
///
/// # Returns
///
/// Combined candidate [`Record`] vector across all joined tables.
fn execute_equi_or_cross_joins(
    db: &LinkedDatabase,
    schemas: &[&TableSchema],
    initial_rows: Vec<Record>,
    where_clause: Option<&Expression>,
) -> Vec<Record> {
    let mut all_rows = initial_rows;
    for (join_pos, schema_ref) in schemas.iter().enumerate().skip(1) {
        let table_rows = get_or_synthesize_table_rows(db, &schema_ref.name);
        let equi_fk_idx = where_clause.and_then(|expr| {
            try_find_equi_join_on_pk(
                schemas.get(..join_pos).unwrap_or_default(),
                schema_ref,
                expr,
            )
        });
        let pk_idx_opt = schema_ref.columns.iter().position(|c| c.primary_key);
        let pk_map: Option<BTreeMap<FieldValue, usize>> =
            equi_fk_idx.zip(pk_idx_opt).map(|(_, pk_col_idx)| {
                table_rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, row)| row.get(pk_col_idx).map(|v| (v.clone(), i)))
                    .collect()
            });

        let mut new_rows = Vec::new();
        if let (Some(fk_idx), Some(ref index)) = (equi_fk_idx, pk_map) {
            for existing in &all_rows {
                if let Some(joined) = existing
                    .get(fk_idx)
                    .and_then(|fk_val| index.get(fk_val))
                    .and_then(|&row_id| table_rows.get(row_id))
                {
                    new_rows.push(append_joined_record(existing, joined));
                }
            }
        } else {
            for existing in &all_rows {
                for r in &table_rows {
                    new_rows.push(append_joined_record(existing, r));
                }
            }
        }
        all_rows = new_rows;
    }
    all_rows
}

/// Projects matched `SELECT` rows onto requested column names while preserving stream payloads.
///
/// # Arguments
///
/// * `columns` - Requested projection columns (empty slice selects all columns `*`).
/// * `schemas` - Schemas of all participating `FROM` tables.
/// * `matching_rows` - Filtered and sorted rows prior to column projection.
///
/// # Returns
///
/// Tuple of `(projected_column_names, projected_records)`.
///
/// # Errors
///
/// Returns [`MsiError::Sql`] if any requested column name cannot be resolved against `schemas`.
fn project_select_rows(
    columns: &[crate::database::sql::ast::ColumnName],
    schemas: &[&TableSchema],
    matching_rows: Vec<Record>,
) -> Result<(Vec<crate::database::sql::ast::ColumnName>, Vec<Record>)> {
    if columns.is_empty() {
        let mut col_names = Vec::new();
        for s in schemas {
            for c in &s.columns {
                col_names.push(crate::database::sql::ast::ColumnName(c.name.clone()));
            }
        }
        return Ok((col_names, matching_rows));
    }

    let mut col_indices = Vec::new();
    for col_name in columns {
        col_indices.push(find_column_index(schemas, col_name.as_str())?);
    }

    let mut projected = Vec::new();
    for r in matching_rows {
        let mut new_r = Record::new();
        for (new_idx, &idx) in col_indices.iter().enumerate() {
            if let Some(val) = r.get(idx) {
                new_r.push(val.clone());
                if let Some(stream_bytes) = r.get_stream_bytes(idx) {
                    new_r.set_stream_bytes(new_idx, stream_bytes.to_vec());
                }
            } else {
                new_r.push(FieldValue::Null);
            }
        }
        projected.push(new_r);
    }
    Ok((columns.to_vec(), projected))
}

/// Executes a `SELECT` query against `db` with optional equi-joins, `WHERE` filtering, `ORDER BY`, and `DISTINCT`.
///
/// # Arguments
///
/// * `db` - Target database to query.
/// * `distinct` - Whether `DISTINCT` deduplication is enabled.
/// * `columns` - Projected columns (empty for `*`).
/// * `table` - Primary table name.
/// * `joins` - Additional joined table names.
/// * `where_clause` - Optional `WHERE` filter expression.
/// * `order_by` - Optional `ORDER BY` terms.
/// * `params` - Parameter bindings for `?` placeholders.
///
/// # Returns
///
/// [`QueryResult::Select`] containing projected columns and matching records.
///
/// # Errors
///
/// Returns [`crate::MsiError::Sql`] if any referenced table or column does not exist.
#[allow(
    clippy::too_many_arguments,
    reason = "Function signature mirrors multi-column MSI table schema or Win32/C-ABI export contract"
)]
fn execute_select_query(
    db: &LinkedDatabase,
    distinct: bool,
    columns: &[crate::database::sql::ast::ColumnName],
    table: &crate::database::sql::ast::TableName,
    joins: &[crate::database::sql::ast::TableName],
    where_clause: Option<&Expression>,
    order_by: &[OrderByTerm],
    params: &[FieldValue],
) -> Result<QueryResult> {
    let primary_schema = resolve_or_synthesize_schema(db, table.as_str())?;
    let mut schemas = vec![&primary_schema];
    for j in joins {
        let s = db
            .catalog
            .get_table(j.as_str())
            .ok_or_else(|| MsiError::Sql {
                message: format!("table '{}' does not exist in database", j.as_str()),
            })?;
        schemas.push(s);
    }

    let is_regular_primary = !matches!(
        primary_schema.name.as_str(),
        "_Tables" | "_Columns" | "_Streams" | "_Storages" | "_TransformView"
    ) && db.catalog.get_table(&primary_schema.name).is_some();

    let initial_rows: Vec<Record> = if joins.is_empty() && is_regular_primary {
        if let Some(pk) = where_clause.and_then(|expr| try_extract_pk_probe(&primary_schema, expr))
        {
            db.get_record_by_pk(&primary_schema.name, &pk)
                .cloned()
                .into_iter()
                .collect()
        } else {
            get_or_synthesize_table_rows(db, &primary_schema.name)
        }
    } else {
        get_or_synthesize_table_rows(db, &primary_schema.name)
    };

    let all_rows = execute_equi_or_cross_joins(db, &schemas, initial_rows, where_clause);

    let mut matching_rows = Vec::new();
    let mut param_idx = 0;
    for r in all_rows {
        if let Some(expr) = where_clause {
            if eval_expression(expr, &r, &schemas, params, &mut param_idx)? {
                matching_rows.push(r);
            }
        } else {
            matching_rows.push(r);
        }
    }

    if !order_by.is_empty() {
        sort_records(&mut matching_rows, order_by, &schemas);
    }

    let (proj_cols, proj_rows) = project_select_rows(columns, &schemas, matching_rows)?;
    let final_rows = if distinct {
        let mut seen = Vec::new();
        for r in proj_rows {
            if !seen.contains(&r) {
                seen.push(r);
            }
        }
        seen
    } else {
        proj_rows
    };

    Ok(QueryResult::Select {
        columns: proj_cols.into_iter().map(|c| c.0).collect(),
        rows: final_rows,
    })
}

/// Executes a SQL query against a [`LinkedDatabase`] with optional parameterized bindings.
///
/// # Arguments
///
/// * `db` - Target database to query or modify.
/// * `sql` - Raw SQL query text.
/// * `params` - Optional positional parameter bindings for `?` placeholders.
///
/// # Returns
///
/// Query execution result.
///
/// # Errors
///
/// Returns [`crate::MsiError`] on syntax error, type violation, or primary key constraint failure.
pub fn execute_sql(
    db: &mut LinkedDatabase,
    sql: &str,
    params: &[FieldValue],
) -> Result<QueryResult> {
    let mut lexer = Lexer::new(sql);
    let tokens = lexer.tokenize()?;
    let mut parser = Parser::new(tokens);
    let stmt = parser.parse()?;

    execute_statement(db, &stmt, params)
}

/// Executes a SQL statement with parameters and binary stream buffers supplied via a [`Record`].
///
/// Positional `?` placeholders bind `param_record.fields()` in order, and any stream buffer
/// attached at the corresponding zero-based parameter index (`param_record.get_stream_bytes(i)`)
/// is propagated onto target `Stream` columns (`_Streams`, `_Storages`, `Binary`, `Icon`) without
/// ever interpreting SQL string literals as host filesystem paths.
///
/// # Arguments
///
/// * `db` - Target database to query or mutate.
/// * `sql` - SQL query text with optional `?` parameter placeholders.
/// * `param_record` - Bound parameter [`Record`] carrying scalar values and optional stream bytes.
///
/// # Returns
///
/// Query execution result.
///
/// # Errors
///
/// Returns [`crate::MsiError`] on syntax error, missing parameter, type mismatch, or PK conflict.
pub fn execute_sql_with_record(
    db: &mut LinkedDatabase,
    sql: &str,
    param_record: &Record,
) -> Result<QueryResult> {
    let mut lexer = Lexer::new(sql);
    let tokens = lexer.tokenize()?;
    let mut parser = Parser::new(tokens);
    let stmt = parser.parse()?;

    execute_statement_with_record(db, &stmt, param_record)
}

/// Executes a parsed [`Statement`] against a [`LinkedDatabase`].
///
/// # Arguments
///
/// * `db` - Target database.
/// * `stmt` - Parsed SQL statement AST.
/// * `params` - Parameter bindings for `?` placeholders.
///
/// # Returns
///
/// Query execution result.
///
/// # Errors
///
/// Returns [`crate::MsiError`] on constraint violation or schema failure.
pub fn execute_statement(
    db: &mut LinkedDatabase,
    stmt: &Statement,
    params: &[FieldValue],
) -> Result<QueryResult> {
    execute_statement_inner(db, stmt, params, None)
}

/// Executes a parsed [`Statement`] against a [`LinkedDatabase`] using a bound parameter [`Record`].
///
/// # Arguments
///
/// * `db` - Target database.
/// * `stmt` - Parsed SQL statement AST.
/// * `param_record` - Bound parameter [`Record`] carrying scalar values and optional stream bytes.
///
/// # Returns
///
/// Query execution result.
///
/// # Errors
///
/// Returns [`crate::MsiError`] on constraint violation or schema failure.
pub fn execute_statement_with_record(
    db: &mut LinkedDatabase,
    stmt: &Statement,
    param_record: &Record,
) -> Result<QueryResult> {
    execute_statement_inner(db, stmt, param_record.fields(), Some(param_record))
}

/// Inserts a row into `_Streams` or `_Storages` virtual tables.
///
/// # Arguments
///
/// * `db` - Target database owning the virtual stream/storage maps.
/// * `table_name` - Virtual table name (`_Streams` or `_Storages`).
/// * `record` - Evaluated row containing stream name and payload.
///
/// # Returns
///
/// [`QueryResult::Modified`] with count `1`.
///
/// # Errors
///
/// Returns [`MsiError::VirtualTableError`] on missing string key or [`MsiError::Sql`] on duplicate key.
fn insert_virtual_stream_row(
    db: &mut LinkedDatabase,
    table_name: &str,
    record: &Record,
) -> Result<QueryResult> {
    let Some(FieldValue::String(name)) = record.get(0).cloned() else {
        return Err(MsiError::VirtualTableError {
            table: table_name.to_string(),
            reason: "missing string Name column in virtual table INSERT".to_string(),
        });
    };
    let payload = record.get_stream_bytes(1).map_or_else(
        || match record.get(1) {
            Some(FieldValue::String(s)) => s.as_bytes().to_vec(),
            _ => Vec::new(),
        },
        <[u8]>::to_vec,
    );
    let store = if table_name == "_Streams" {
        &mut db.embedded_cabinets
    } else {
        &mut db.embedded_storages
    };
    if store.contains_key(&name) {
        return Err(MsiError::Sql {
            message: format!("duplicate primary key in table '{table_name}'"),
        });
    }
    store.insert(name, payload);
    Ok(QueryResult::Modified(1))
}

/// Executes an `INSERT INTO` SQL statement against `db`.
///
/// # Arguments
///
/// * `db` - Target database to mutate.
/// * `table` - Destination table identifier.
/// * `columns` - Optional explicit column name list.
/// * `values` - Value expressions corresponding to `columns` or table schema order.
/// * `params` - Positional parameter values.
/// * `param_record` - Optional parameter [`Record`] carrying binary stream payloads.
///
/// # Returns
///
/// [`QueryResult::Modified`] with count `1`.
///
/// # Errors
///
/// Returns [`MsiError::Sql`] or [`MsiError::VirtualTableError`] on schema, nullability, or primary-key violations.
fn execute_insert_statement(
    db: &mut LinkedDatabase,
    table: &crate::database::sql::ast::TableName,
    columns: Option<&[crate::database::sql::ast::ColumnName]>,
    values: &[SqlValue],
    params: &[FieldValue],
    param_record: Option<&Record>,
) -> Result<QueryResult> {
    let schema_owned = resolve_or_synthesize_schema(db, table.as_str())?;
    let schema = &schema_owned;
    let mut record = Record::new();
    let mut param_idx = 0;

    if let Some(col_names) = columns {
        if col_names.len() != values.len() {
            return Err(MsiError::Sql {
                message: "column count does not match values count in INSERT".to_string(),
            });
        }
        for (col_idx, col) in schema.columns.iter().enumerate() {
            if let Some(pos) = col_names
                .iter()
                .position(|c| c.0.eq_ignore_ascii_case(&col.name))
            {
                let bound_idx = param_idx;
                let sql_val = crate::error::slice_get(values, pos)?;
                let fv = resolve_sql_value(sql_val, params, &mut param_idx, None, None)?;
                record.push(fv);
                if matches!(sql_val, SqlValue::Parameter) {
                    if let Some(bytes) = param_record.and_then(|pr| pr.get_stream_bytes(bound_idx))
                    {
                        record.set_stream_bytes(col_idx, bytes.to_vec());
                    }
                }
            } else if col.nullable {
                record.push(FieldValue::Null);
            } else {
                return Err(MsiError::Sql {
                    message: format!("missing non-null column '{}' in INSERT", col.name),
                });
            }
        }
    } else {
        for (col_idx, v) in values.iter().enumerate() {
            let bound_idx = param_idx;
            let fv = resolve_sql_value(v, params, &mut param_idx, None, None)?;
            record.push(fv);
            if matches!(v, SqlValue::Parameter) {
                if let Some(bytes) = param_record.and_then(|pr| pr.get_stream_bytes(bound_idx)) {
                    record.set_stream_bytes(col_idx, bytes.to_vec());
                }
            }
        }
    }

    if table.as_str() == "_Streams" || table.as_str() == "_Storages" {
        return insert_virtual_stream_row(db, table.as_str(), &record);
    }

    let pk_indices: Vec<usize> = schema
        .columns
        .iter()
        .enumerate()
        .filter_map(|(idx, c)| c.primary_key.then_some(idx))
        .collect();

    if !pk_indices.is_empty() {
        let candidate_pk = Database::extract_primary_key(&pk_indices, &record);
        if db
            .primary_key_index(table.as_str())
            .contains_key(&candidate_pk)
        {
            return Err(MsiError::Sql {
                message: format!(
                    "duplicate primary key in table '{table_str}'",
                    table_str = table.as_str()
                ),
            });
        }
    }

    db.tables
        .entry(table.as_str().to_string())
        .or_default()
        .push(record);
    Ok(QueryResult::Modified(1))
}

/// Applies `UPDATE` assignments to `_Streams` or `_Storages` virtual tables.
///
/// # Arguments
///
/// * `db` - Target database owning the virtual stream/storage maps.
/// * `table_name` - Virtual table name (`_Streams` or `_Storages`).
/// * `schema` - Synthesized virtual table schema.
/// * `assign_indices` - Resolved `(column_index, SqlValue)` pairs.
/// * `where_clause` - Optional `WHERE` filter expression.
/// * `params` - Positional parameter values.
/// * `param_record` - Optional parameter [`Record`] carrying binary stream payloads.
///
/// # Returns
///
/// [`QueryResult::Modified`] with the count of updated virtual rows.
///
/// # Errors
///
/// Returns [`MsiError::Sql`] if predicate evaluation or parameter binding fails.
fn update_virtual_stream_rows(
    db: &mut LinkedDatabase,
    table_name: &str,
    schema: &TableSchema,
    assign_indices: &[(usize, &SqlValue)],
    where_clause: Option<&Expression>,
    params: &[FieldValue],
    param_record: Option<&Record>,
) -> Result<QueryResult> {
    let mut synth_rows = get_or_synthesize_table_rows(db, table_name);
    let mut modified_count = 0_usize;
    let mut param_idx = 0;
    for r in &mut synth_rows {
        let matches = if let Some(expr) = where_clause {
            eval_expression(expr, r, &[schema], params, &mut param_idx)?
        } else {
            true
        };
        if matches {
            let old_name = db.get_string_field(r, 0).map(str::to_owned);
            for (idx, val) in assign_indices {
                let bound_idx = param_idx;
                let fv = resolve_sql_value(val, params, &mut param_idx, None, None)?;
                let bound_stream = if matches!(val, SqlValue::Parameter) {
                    param_record
                        .and_then(|pr| pr.get_stream_bytes(bound_idx))
                        .map(<[u8]>::to_vec)
                } else {
                    None
                };
                r.set(*idx, fv.clone());
                if *idx == 1 {
                    let bytes = bound_stream.unwrap_or_else(|| match &fv {
                        FieldValue::String(s) => s.as_bytes().to_vec(),
                        _ => Vec::new(),
                    });
                    r.set_stream_bytes(1, bytes);
                }
            }
            if let Some(FieldValue::String(new_name)) = r.get(0).cloned() {
                let bytes = r.get_stream_bytes(1).unwrap_or_default().to_vec();
                let store = if table_name == "_Streams" {
                    &mut db.embedded_cabinets
                } else {
                    &mut db.embedded_storages
                };
                if let Some(prev) = old_name.filter(|p| p != &new_name) {
                    store.remove(&prev);
                }
                store.insert(new_name, bytes);
            }
            modified_count = modified_count.saturating_add(1);
        }
    }
    Ok(QueryResult::Modified(modified_count))
}

/// Executes an `UPDATE` SQL statement against `db`.
///
/// # Arguments
///
/// * `db` - Target database to mutate.
/// * `table` - Target table identifier.
/// * `assignments` - Column assignment pairs.
/// * `where_clause` - Optional `WHERE` filter expression.
/// * `params` - Positional parameter values.
/// * `param_record` - Optional parameter [`Record`] carrying binary stream payloads.
///
/// # Returns
///
/// [`QueryResult::Modified`] with the count of updated rows.
///
/// # Errors
///
/// Returns [`MsiError::Sql`] if the table/column is missing or parameter resolution fails.
fn execute_update_statement(
    db: &mut LinkedDatabase,
    table: &crate::database::sql::ast::TableName,
    assignments: &[(crate::database::sql::ast::ColumnName, SqlValue)],
    where_clause: Option<&Expression>,
    params: &[FieldValue],
    param_record: Option<&Record>,
) -> Result<QueryResult> {
    let schema_owned = resolve_or_synthesize_schema(db, table.as_str())?;
    let schema = &schema_owned;

    let mut assign_indices = Vec::new();
    for (col_name, val) in assignments {
        let idx = schema
            .columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(col_name.as_str()))
            .ok_or_else(|| MsiError::Sql {
                message: format!(
                    "column '{}' does not exist in table '{}'",
                    col_name.as_str(),
                    table.as_str()
                ),
            })?;
        assign_indices.push((idx, val));
    }

    if table.as_str() == "_Streams" || table.as_str() == "_Storages" {
        return update_virtual_stream_rows(
            db,
            table.as_str(),
            schema,
            &assign_indices,
            where_clause,
            params,
            param_record,
        );
    }

    let rows = db.tables.entry(table.as_str().to_string()).or_default();
    let mut modified_count = 0_usize;
    let mut param_idx = 0;

    for r in rows.iter_mut() {
        let matches = if let Some(expr) = where_clause {
            eval_expression(expr, r, &[schema], params, &mut param_idx)?
        } else {
            true
        };
        if matches {
            for (idx, val) in &assign_indices {
                let bound_idx = param_idx;
                let fv = resolve_sql_value(val, params, &mut param_idx, None, None)?;
                r.set(*idx, fv);
                if matches!(val, SqlValue::Parameter) {
                    if let Some(stream_bytes) = param_record
                        .and_then(|pr| pr.get_stream_bytes(bound_idx))
                        .map(<[u8]>::to_vec)
                    {
                        r.set_stream_bytes(*idx, stream_bytes);
                    }
                }
            }
            modified_count = modified_count.saturating_add(1);
        }
    }

    Ok(QueryResult::Modified(modified_count))
}

/// Executes a `DELETE FROM` SQL statement against `db`.
///
/// # Arguments
///
/// * `db` - Target database to mutate.
/// * `table` - Target table identifier.
/// * `where_clause` - Optional `WHERE` filter expression.
/// * `params` - Positional parameter values.
///
/// # Returns
///
/// [`QueryResult::Modified`] with the count of removed rows.
///
/// # Errors
///
/// Returns [`MsiError::Sql`] if the table does not exist or `WHERE` evaluation fails.
fn execute_delete_statement(
    db: &mut LinkedDatabase,
    table: &crate::database::sql::ast::TableName,
    where_clause: Option<&Expression>,
    params: &[FieldValue],
) -> Result<QueryResult> {
    let schema_owned = resolve_or_synthesize_schema(db, table.as_str())?;
    let schema = &schema_owned;

    if table.as_str() == "_Streams" || table.as_str() == "_Storages" {
        let synth_rows = get_or_synthesize_table_rows(db, table.as_str());
        let mut param_idx = 0;
        let mut deleted_names: Vec<String> = Vec::new();
        for r in &synth_rows {
            let should_delete = if let Some(expr) = where_clause {
                eval_expression(expr, r, &[schema], params, &mut param_idx)?
            } else {
                true
            };
            if should_delete {
                deleted_names.push(r.get(0).map_or_else(String::new, ToString::to_string));
            }
        }
        let deleted_count = deleted_names.len();
        for name in deleted_names {
            if table.as_str() == "_Streams" {
                db.embedded_cabinets.remove(&name);
            } else {
                db.embedded_storages.remove(&name);
            }
        }
        return Ok(QueryResult::Modified(deleted_count));
    }

    let rows = db.tables.entry(table.as_str().to_string()).or_default();
    let initial_len = rows.len();
    let mut param_idx = 0;

    if let Some(expr) = where_clause {
        let mut kept = Vec::new();
        for r in rows.drain(..) {
            if !eval_expression(expr, &r, &[schema], params, &mut param_idx)? {
                kept.push(r);
            }
        }
        *rows = kept;
    } else {
        rows.clear();
    }

    Ok(QueryResult::Modified(
        initial_len.saturating_sub(rows.len()),
    ))
}

/// Converts a parsed [`SqlColumnDef`] into a database catalog [`ColumnDef`].
///
/// # Arguments
///
/// * `c` - Parsed SQL column specification from `CREATE TABLE` or `ALTER TABLE`.
///
/// # Returns
///
/// Constructed [`ColumnDef`] with matching nullability, primary-key, and localizable flags.
fn sql_column_to_def(c: &SqlColumnDef) -> ColumnDef {
    let dt = match c.data_type {
        SqlType::String => DataType::String { max_len: c.length },
        SqlType::Short => DataType::Short,
        SqlType::Long => DataType::Long,
        SqlType::Stream => DataType::Stream,
    };
    let mut col_def = ColumnDef::new(c.name.as_str(), dt);
    if !c.not_null {
        col_def = col_def.nullable();
    }
    if c.primary_key {
        col_def = col_def.primary_key();
    }
    if c.localizable {
        col_def = col_def.localizable();
    }
    col_def
}

/// Drops `table_name` from `db`, purging any associated `_Streams` rows.
///
/// # Arguments
///
/// * `db` - Mutable target database.
/// * `table_name` - Name of the table to remove.
///
/// # Returns
///
/// [`QueryResult::SchemaChanged`].
fn execute_drop_table(db: &mut LinkedDatabase, table_name: &str) -> QueryResult {
    if let Some(schema) = db.catalog.get_table(table_name) {
        let has_stream_col = schema
            .columns
            .iter()
            .any(|c| matches!(c.data_type, DataType::Stream));
        if has_stream_col {
            if let Some(streams) = db.tables.get_mut("_Streams") {
                let prefix = format!("{table_name}.");
                streams.retain(|r| {
                    if let Some(FieldValue::String(name)) = r.get(0) {
                        !name.starts_with(&prefix)
                    } else {
                        true
                    }
                });
            }
        }
    }

    db.tables.remove(table_name);
    db.catalog.remove_table(table_name);
    QueryResult::SchemaChanged
}

/// Executes a parsed [`Statement`] against `db`.
///
/// # Arguments
///
/// * `db` - Target database.
/// * `stmt` - Parsed SQL statement.
/// * `params` - Positional [`FieldValue`] parameters.
/// * `param_record` - Optional parameter [`Record`] supplying stream payloads.
///
/// # Returns
///
/// Resulting [`QueryResult`].
///
/// # Errors
///
/// Returns [`MsiError`] on schema, constraint, or evaluation failure.
fn execute_statement_inner(
    db: &mut LinkedDatabase,
    stmt: &Statement,
    params: &[FieldValue],
    param_record: Option<&Record>,
) -> Result<QueryResult> {
    match stmt {
        Statement::Select {
            distinct,
            columns,
            table,
            joins,
            where_clause,
            order_by,
        } => execute_select_query(
            db,
            *distinct,
            columns,
            table,
            joins,
            where_clause.as_ref(),
            order_by,
            params,
        ),
        Statement::Insert {
            table,
            columns,
            values,
        } => execute_insert_statement(db, table, columns.as_deref(), values, params, param_record),
        Statement::Update {
            table,
            assignments,
            where_clause,
        } => execute_update_statement(
            db,
            table,
            assignments,
            where_clause.as_ref(),
            params,
            param_record,
        ),
        Statement::Delete {
            table,
            where_clause,
        } => execute_delete_statement(db, table, where_clause.as_ref(), params),
        Statement::CreateTable { table, columns } => {
            let mut table_schema = TableSchema::new(table.as_str());
            for c in columns {
                table_schema = table_schema.with_column(sql_column_to_def(c));
            }
            drop(db.catalog.add_table(table_schema));
            db.tables.insert(table.as_str().to_string(), Vec::new());
            Ok(QueryResult::SchemaChanged)
        }
        Statement::AlterTable { table, column, .. } => {
            let mut schema = db
                .catalog
                .get_table(table.as_str())
                .cloned()
                .ok_or_else(|| MsiError::Sql {
                    message: format!("table '{}' does not exist in database", table.as_str()),
                })?;

            if let Some(column) = column.as_ref() {
                schema = schema.with_column(sql_column_to_def(column));
                drop(db.catalog.add_table(schema));
            }
            Ok(QueryResult::SchemaChanged)
        }
        Statement::DropTable { table } => Ok(execute_drop_table(db, table.as_str())),
    }
}

/// Resolves a [`SqlValue`] into a typed [`FieldValue`].
///
/// # Arguments
///
/// * `val` - AST [`SqlValue`] literal, column reference, or parameter placeholder.
/// * `params` - Bound query parameter slice.
/// * `param_idx` - Mutable index into `params` incremented when consuming a `?` placeholder.
/// * `record` - Optional current row [`Record`] for resolving column references.
/// * `schemas` - Optional table schemas for resolving column names to field indices.
///
/// # Returns
///
/// Resolved [`FieldValue`].
fn resolve_sql_value(
    val: &SqlValue,
    params: &[FieldValue],
    param_idx: &mut usize,
    record: Option<&Record>,
    schemas: Option<&[&TableSchema]>,
) -> Result<FieldValue> {
    match val {
        SqlValue::Column(col_name) => {
            if let (Some(r), Some(s)) = (record, schemas) {
                let idx = find_column_index(s, col_name.as_str())?;
                Ok(r.get(idx).cloned().unwrap_or(FieldValue::Null))
            } else {
                Err(MsiError::Sql {
                    message: format!(
                        "Cannot evaluate column {} in this context",
                        col_name.as_str()
                    ),
                })
            }
        }
        SqlValue::String(s) => Ok(FieldValue::String(s.clone())),
        SqlValue::Integer(n) => Ok(FieldValue::Long(*n)),
        SqlValue::Null => Ok(FieldValue::Null),
        SqlValue::Parameter => {
            if *param_idx < params.len() {
                let res = crate::error::slice_get(params, *param_idx)?.clone();
                *param_idx = (*param_idx).saturating_add(1);
                Ok(res)
            } else {
                Err(MsiError::Sql {
                    message: format!("missing parameter binding at index {param_idx}"),
                })
            }
        }
    }
}

/// Finds the index of a column in a list of schemas, handling optional table prefixes.
///
/// # Arguments
///
/// * `schemas` - Slice of joined [`TableSchema`] references.
/// * `col_ref` - Column name or `Table.Column` qualified reference.
///
/// # Returns
///
/// Zero-based field index in the joined record.
fn find_column_index(schemas: &[&TableSchema], col_ref: &str) -> Result<usize> {
    let mut match_idx = None;
    let mut current_offset = 0_usize;

    let parts: Vec<&str> = col_ref.split('.').collect();
    let (target_table, target_col) = if parts.len() == 2 {
        (
            Some(parts.first().copied().unwrap_or_default()),
            parts.get(1).copied().unwrap_or_default(),
        )
    } else {
        (None, col_ref)
    };

    for schema in schemas {
        for col in &schema.columns {
            let table_matches = target_table.is_none_or(|t| t.eq_ignore_ascii_case(&schema.name));
            if table_matches && col.name.eq_ignore_ascii_case(target_col) {
                if match_idx.is_some() {
                    return Err(MsiError::Sql {
                        message: format!("ambiguous column reference '{col_ref}'"),
                    });
                }
                match_idx = Some(current_offset);
            }
            current_offset = current_offset.saturating_add(1);
        }
    }

    match_idx.ok_or_else(|| MsiError::Sql {
        message: format!("column '{col_ref}' not found in any of the joined tables"),
    })
}

/// Evaluates an SQL expression against a record.
fn eval_expression(
    expr: &Expression,
    record: &Record,
    schemas: &[&TableSchema],
    params: &[FieldValue],
    param_idx: &mut usize,
) -> Result<bool> {
    match expr {
        Expression::Comparison { column, op, value } => {
            let col_idx = find_column_index(schemas, column.as_str())?;

            let left = record.get(col_idx).unwrap_or(&FieldValue::Null);
            let right = resolve_sql_value(value, params, param_idx, Some(record), Some(schemas))?;

            Ok(eval_binary_op(left, *op, &right))
        }
        Expression::IsNull { column, negated } => {
            let col_idx = find_column_index(schemas, column.as_str())?;

            let is_null = record.get(col_idx).is_none_or(FieldValue::is_null);
            if *negated {
                Ok(!is_null)
            } else {
                Ok(is_null)
            }
        }
        Expression::And(left, right) => {
            let l = eval_expression(left, record, schemas, params, param_idx)?;
            let r = eval_expression(right, record, schemas, params, param_idx)?;
            Ok(l && r)
        }
        Expression::Or(left, right) => {
            let l = eval_expression(left, record, schemas, params, param_idx)?;
            let r = eval_expression(right, record, schemas, params, param_idx)?;
            Ok(l || r)
        }
        Expression::Not(inner) => {
            let res = eval_expression(inner, record, schemas, params, param_idx)?;
            Ok(!res)
        }
    }
}

/// Compares two field values according to a binary operator.
///
/// # Arguments
///
/// * `left` - Left-hand [`FieldValue`].
/// * `op` - Relational [`BinaryOp`] operator.
/// * `right` - Right-hand [`FieldValue`].
///
/// # Returns
///
/// `true` if the comparison holds, `false` otherwise.
fn eval_binary_op(left: &FieldValue, op: BinaryOp, right: &FieldValue) -> bool {
    match (left, right) {
        (FieldValue::Null, FieldValue::Null) => op == BinaryOp::Equal,
        (FieldValue::Null, _) | (_, FieldValue::Null) => op == BinaryOp::NotEqual,
        (FieldValue::String(s1), FieldValue::String(s2)) => match op {
            BinaryOp::Equal => s1 == s2,
            BinaryOp::NotEqual => s1 != s2,
            BinaryOp::LessThan => s1 < s2,
            BinaryOp::GreaterThan => s1 > s2,
            BinaryOp::LessOrEqual => s1 <= s2,
            BinaryOp::GreaterOrEqual => s1 >= s2,
            BinaryOp::Like => match_like_pattern(s1, s2),
            BinaryOp::BitwiseAnd => s1.contains(s2.as_str()),
        },
        (FieldValue::Short(n1), FieldValue::Short(n2)) => {
            eval_num_op(i32::from(*n1), op, i32::from(*n2))
        }
        (FieldValue::Long(n1), FieldValue::Long(n2)) => eval_num_op(*n1, op, *n2),
        (FieldValue::Short(n1), FieldValue::Long(n2)) => eval_num_op(i32::from(*n1), op, *n2),
        (FieldValue::Long(n1), FieldValue::Short(n2)) => eval_num_op(*n1, op, i32::from(*n2)),
        _ => false,
    }
}

/// Compares two numeric values according to a binary operator.
///
/// # Arguments
///
/// * `n1` - Left-hand 32-bit signed integer.
/// * `op` - Relational [`BinaryOp`] operator.
/// * `n2` - Right-hand 32-bit signed integer.
///
/// # Returns
///
/// `true` if `n1 op n2` holds, `false` otherwise.
const fn eval_num_op(n1: i32, op: BinaryOp, n2: i32) -> bool {
    match op {
        BinaryOp::Equal => n1 == n2,
        BinaryOp::NotEqual => n1 != n2,
        BinaryOp::LessThan => n1 < n2,
        BinaryOp::GreaterThan => n1 > n2,
        BinaryOp::LessOrEqual => n1 <= n2,
        BinaryOp::GreaterOrEqual => n1 >= n2,
        BinaryOp::Like => false,
        BinaryOp::BitwiseAnd => (n1 & n2) != 0,
    }
}

/// Matches simple SQL `LIKE` wildcard patterns (`%` for any string, `_` for single char).
///
/// # Arguments
///
/// * `text` - Input string to test.
/// * `pattern` - SQL `LIKE` pattern containing `%` or `_` wildcards.
///
/// # Returns
///
/// `true` if `text` matches `pattern`, `false` otherwise.
fn match_like_pattern(text: &str, pattern: &str) -> bool {
    let mut text_chars = text.chars();
    let mut pattern_chars = pattern.chars().peekable();

    while let Some(pc) = pattern_chars.next() {
        match pc {
            '%' => {
                if pattern_chars.peek().is_none() {
                    return true;
                }
                let rest_pattern: String = pattern_chars.collect();
                while !text_chars.clone().collect::<String>().is_empty() {
                    if match_like_pattern(&text_chars.clone().collect::<String>(), &rest_pattern) {
                        return true;
                    }
                    text_chars.next();
                }
                return false;
            }
            '_' => {
                if text_chars.next().is_none() {
                    return false;
                }
            }
            literal => {
                if text_chars.next() != Some(literal) {
                    return false;
                }
            }
        }
    }

    text_chars.next().is_none()
}

/// Sorts records in-place by `ORDER BY` terms.
///
/// # Arguments
///
/// * `records` - Mutable slice of [`Record`] rows to sort.
/// * `order_by` - Slice of [`OrderByTerm`] sort keys and directions.
/// * `schemas` - Slice of [`TableSchema`] definitions for column lookup.
fn sort_records(records: &mut [Record], order_by: &[OrderByTerm], schemas: &[&TableSchema]) {
    let order_indices: Vec<(usize, OrderDirection)> = order_by
        .iter()
        .filter_map(|term| {
            find_column_index(schemas, term.column.as_str())
                .ok()
                .map(|idx| (idx, term.direction))
        })
        .collect();

    records.sort_by(|r1, r2| {
        for &(idx, dir) in &order_indices {
            let v1 = r1.get(idx);
            let v2 = r2.get(idx);
            let ord = match (v1, v2) {
                (Some(FieldValue::Short(s1)), Some(FieldValue::Short(s2))) => s1.cmp(s2),
                (Some(FieldValue::Long(l1)), Some(FieldValue::Long(l2))) => l1.cmp(l2),
                (Some(FieldValue::String(s1)), Some(FieldValue::String(s2))) => s1.cmp(s2),
                (Some(FieldValue::Null), Some(FieldValue::Null)) => Ordering::Equal,
                (Some(FieldValue::Null), _) => Ordering::Less,
                (_, Some(FieldValue::Null)) => Ordering::Greater,
                _ => Ordering::Equal,
            };
            if ord != Ordering::Equal {
                return if dir == OrderDirection::Descending {
                    ord.reverse()
                } else {
                    ord
                };
            }
        }
        Ordering::Equal
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get_select_rows(res: QueryResult) -> Vec<Record> {
        match res {
            QueryResult::Select { rows, .. } => rows,
            QueryResult::Modified(_) | QueryResult::SchemaChanged => Vec::new(),
        }
    }

    #[test]
    fn test_execute_sql_crud_and_schema_lifecycle() {
        let mut db = LinkedDatabase::default();

        // 1. CREATE TABLE
        let create_sql = "CREATE TABLE CustomTest (Id CHAR(72) NOT NULL PRIMARY KEY, Score LONG, Description VARCHAR(255))";
        assert_eq!(
            execute_sql(&mut db, create_sql, &[]).as_ref(),
            Ok(&QueryResult::SchemaChanged)
        );
        assert!(db.tables.contains_key("CustomTest"));

        // 2. INSERT INTO with explicit columns and positional parameters
        let insert_sql =
            "INSERT INTO CustomTest (Id, Score, Description) VALUES ('item1', 100, 'first item')";
        assert_eq!(
            execute_sql(&mut db, insert_sql, &[]).as_ref(),
            Ok(&QueryResult::Modified(1))
        );

        let insert_param_sql = "INSERT INTO CustomTest VALUES (?, ?, ?)";
        let params = vec![
            FieldValue::String("item2".to_string()),
            FieldValue::Long(200),
            FieldValue::String("second item".to_string()),
        ];
        assert_eq!(
            execute_sql(&mut db, insert_param_sql, &params).as_ref(),
            Ok(&QueryResult::Modified(1))
        );

        // Test duplicate primary key error
        assert!(execute_sql(&mut db, insert_sql, &[]).is_err());

        // 3. SELECT query with WHERE and ORDER BY
        let select_sql = "SELECT Id, Score FROM CustomTest WHERE Score >= 100 ORDER BY Score DESC";
        assert_eq!(
            execute_sql(&mut db, select_sql, &[]).as_ref(),
            Ok(&QueryResult::Select {
                columns: vec!["Id".to_string(), "Score".to_string()],
                rows: vec![
                    Record::with_fields(vec![
                        FieldValue::String("item2".to_string()),
                        FieldValue::Long(200),
                    ]),
                    Record::with_fields(vec![
                        FieldValue::String("item1".to_string()),
                        FieldValue::Long(100),
                    ]),
                ],
            })
        );

        // Test SELECT wildcard and DISTINCT
        let select_wildcard = "SELECT * FROM CustomTest WHERE Description LIKE '%item%'";
        assert_eq!(
            execute_sql(&mut db, select_wildcard, &[]).as_ref(),
            Ok(&QueryResult::Select {
                columns: vec![
                    "Id".to_string(),
                    "Score".to_string(),
                    "Description".to_string()
                ],
                rows: vec![
                    Record::with_fields(vec![
                        FieldValue::String("item1".to_string()),
                        FieldValue::Long(100),
                        FieldValue::String("first item".to_string()),
                    ]),
                    Record::with_fields(vec![
                        FieldValue::String("item2".to_string()),
                        FieldValue::Long(200),
                        FieldValue::String("second item".to_string()),
                    ]),
                ],
            })
        );

        // 4. UPDATE query
        let update_sql = "UPDATE CustomTest SET Score = 150 WHERE Id = 'item1'";
        assert_eq!(
            execute_sql(&mut db, update_sql, &[]).as_ref(),
            Ok(&QueryResult::Modified(1))
        );

        // 5. DELETE query
        let delete_sql = "DELETE FROM CustomTest WHERE Score = 150";
        assert_eq!(
            execute_sql(&mut db, delete_sql, &[]).as_ref(),
            Ok(&QueryResult::Modified(1))
        );

        // 6. ALTER TABLE
        let alter_sql = "ALTER TABLE CustomTest ADD ExtraCol SHORT HOLD";
        assert_eq!(
            execute_sql(&mut db, alter_sql, &[]).as_ref(),
            Ok(&QueryResult::SchemaChanged)
        );

        let alter_free_sql = "ALTER TABLE CustomTest FREE";
        assert_eq!(
            execute_sql(&mut db, alter_free_sql, &[]).as_ref(),
            Ok(&QueryResult::SchemaChanged)
        );

        // 7. DROP TABLE
        let drop_sql = "DROP TABLE CustomTest";
        assert_eq!(
            execute_sql(&mut db, drop_sql, &[]).as_ref(),
            Ok(&QueryResult::SchemaChanged)
        );
        assert!(!db.tables.contains_key("CustomTest"));
    }
    /// Verifies `CREATE TABLE`, `DROP TABLE`, `ALTER TABLE` column types, and PK-less `INSERT`.
    #[test]
    fn test_ddl_create_drop_alter_column_types_and_pkless_insert() {
        let mut db = LinkedDatabase::default();

        assert_eq!(
            execute_sql(&mut db, "CREATE TABLE NoPk (Col1 VARCHAR(64))", &[]),
            Ok(QueryResult::SchemaChanged)
        );
        assert_eq!(
            execute_sql(&mut db, "INSERT INTO NoPk VALUES ('val1')", &[]),
            Ok(QueryResult::Modified(1))
        );
        assert_eq!(
            execute_sql(&mut db, "DROP TABLE NonExistent", &[]),
            Ok(QueryResult::SchemaChanged)
        );

        let create_sql = "CREATE TABLE AllTypes (Id CHAR(32) NOT NULL PRIMARY KEY, S SHORT, L LONG, St OBJECT, Txt VARCHAR(64) LOCALIZABLE)";
        assert_eq!(
            execute_sql(&mut db, create_sql, &[]),
            Ok(QueryResult::SchemaChanged)
        );
        for (id, s, l, txt) in [
            ("id1", 10, 100, "text1"),
            ("id2", 20, 200, "text2"),
            ("id3", 30, 300, "text3"),
        ] {
            let ins =
                format!("INSERT INTO AllTypes (Id, S, L, Txt) VALUES ('{id}', {s}, {l}, '{txt}')");
            assert_eq!(
                execute_sql(&mut db, &ins, &[]),
                Ok(QueryResult::Modified(1))
            );
        }

        for alter in [
            "ALTER TABLE AllTypes ADD ExtraLong LONG",
            "ALTER TABLE AllTypes ADD ExtraStream OBJECT",
            "ALTER TABLE AllTypes ADD ExtraLoc VARCHAR LOCALIZABLE",
            "ALTER TABLE AllTypes ADD ExtraPK CHAR(10) NOT NULL PRIMARY KEY",
        ] {
            assert_eq!(
                execute_sql(&mut db, alter, &[]),
                Ok(QueryResult::SchemaChanged)
            );
        }
    }

    /// Verifies `SELECT *`, `SELECT DISTINCT`, short-record `Null` projection, and compound `WHERE` clauses.
    #[test]
    fn test_select_distinct_short_row_projection_and_where_clauses() {
        let mut db = LinkedDatabase::default();
        assert_eq!(
            execute_sql(
                &mut db,
                "CREATE TABLE AllTypes (Id CHAR(32) NOT NULL PRIMARY KEY, S SHORT)",
                &[]
            ),
            Ok(QueryResult::SchemaChanged)
        );
        assert_eq!(
            execute_sql(&mut db, "INSERT INTO AllTypes VALUES ('id1', 10)", &[]),
            Ok(QueryResult::Modified(1))
        );
        assert_eq!(
            execute_sql(&mut db, "SELECT * FROM AllTypes", &[])
                .map(get_select_rows)
                .map(|r| r.len()),
            Ok(1)
        );
        assert_eq!(get_select_rows(QueryResult::Modified(0)), Vec::new());
        assert_eq!(get_select_rows(QueryResult::SchemaChanged), Vec::new());

        assert_eq!(
            execute_sql(
                &mut db,
                "SELECT * FROM AllTypes WHERE Id = 'id1' AND S = 999",
                &[]
            )
            .map(get_select_rows)
            .map(|r| r.len()),
            Ok(0)
        );

        assert_eq!(
            execute_sql(
                &mut db,
                "CREATE TABLE ShortRows (Col1 CHAR(10) NOT NULL PRIMARY KEY, Col2 LONG)",
                &[]
            ),
            Ok(QueryResult::SchemaChanged)
        );
        let mut short_rec = Record::new();
        short_rec.push(FieldValue::String("pk_only".to_string()));
        db.tables.insert("ShortRows".to_string(), vec![short_rec]);
        assert_eq!(
            execute_sql(&mut db, "SELECT Col2 FROM ShortRows", &[]),
            Ok(QueryResult::Select {
                columns: vec!["Col2".to_string()],
                rows: vec![Record::with_fields(vec![FieldValue::Null])],
            })
        );

        db.tables.insert(
            "ShortRows".to_string(),
            vec![
                Record::with_fields(vec![
                    FieldValue::String("same".to_string()),
                    FieldValue::Long(5),
                ]),
                Record::with_fields(vec![
                    FieldValue::String("same".to_string()),
                    FieldValue::Long(5),
                ]),
            ],
        );
        assert_eq!(
            execute_sql(&mut db, "SELECT DISTINCT Col1 FROM ShortRows", &[]),
            Ok(QueryResult::Select {
                columns: vec!["Col1".to_string()],
                rows: vec![Record::with_fields(vec![FieldValue::String(
                    "same".to_string()
                )])],
            })
        );
    }

    /// Verifies exact `MsiError` rejection on missing SQL bind parameters, unknown columns, and invalid DML.
    #[test]
    fn test_dml_parameter_and_column_validation_errors() {
        let mut db = LinkedDatabase::default();
        assert_eq!(
            execute_sql(
                &mut db,
                "CREATE TABLE AllTypes (Id CHAR(32) NOT NULL PRIMARY KEY, S SHORT)",
                &[]
            ),
            Ok(QueryResult::SchemaChanged)
        );
        assert_eq!(
            execute_sql(&mut db, "INSERT INTO AllTypes VALUES ('id1', 10)", &[]),
            Ok(QueryResult::Modified(1))
        );
        assert_eq!(
            execute_sql(&mut db, "CREATE TABLE NoPk (Col1 VARCHAR(64))", &[]),
            Ok(QueryResult::SchemaChanged)
        );
        assert_eq!(
            execute_sql(
                &mut db,
                "CREATE TABLE ShortRows (Col1 CHAR(10) NOT NULL PRIMARY KEY, Col2 LONG)",
                &[]
            ),
            Ok(QueryResult::SchemaChanged)
        );
        db.add_record(
            "ShortRows",
            Record::with_fields(vec![
                FieldValue::String("same".to_string()),
                FieldValue::Long(5),
            ]),
        );

        for invalid_sql in [
            "INSERT INTO AllTypes (Id, S) VALUES ('bad_count')",
            "INSERT INTO AllTypes (S) VALUES (10)",
            "UPDATE AllTypes SET NonExistent = 1 WHERE Id = 'id1'",
            "SELECT * FROM AllTypes WHERE Id = ?",
            "SELECT * FROM AllTypes WHERE UnknownCol IS NULL",
            "SELECT * FROM AllTypes WHERE UnknownCol IS NOT NULL",
            "INSERT INTO NoPk (Col1) VALUES (?)",
            "INSERT INTO NoPk VALUES (?)",
            "UPDATE ShortRows SET Col2 = ? WHERE Col1 = 'same'",
            "UPDATE ShortRows SET Col2 = 1 WHERE UnknownCol = 1",
            "SELECT * FROM ShortRows WHERE UnknownCol = 1 AND Col1 = 'same'",
            "SELECT * FROM ShortRows WHERE Col1 = 'same' AND UnknownCol = 1",
            "SELECT * FROM ShortRows WHERE UnknownCol = 1 OR Col1 = 'same'",
            "SELECT * FROM ShortRows WHERE Col1 = 'same' OR UnknownCol = 1",
            "SELECT * FROM ShortRows WHERE NOT UnknownCol = 1",
            "DELETE FROM ShortRows WHERE UnknownCol = 1",
            "'unclosed string token",
        ] {
            assert!(
                matches!(
                    execute_sql(&mut db, invalid_sql, &[]),
                    Err(MsiError::Sql { .. })
                ),
                "expected MsiError::Sql for: {invalid_sql}"
            );
        }
    }

    /// Verifies `eval_binary_op`, `eval_num_op`, and SQL `LIKE` wildcard matching (`_`, `%`).
    #[test]
    fn test_eval_binary_op_and_like_pattern_matching() {
        assert!(eval_binary_op(
            &FieldValue::Null,
            BinaryOp::Equal,
            &FieldValue::Null
        ));
        assert!(eval_binary_op(
            &FieldValue::Null,
            BinaryOp::NotEqual,
            &FieldValue::Long(10)
        ));
        assert!(eval_binary_op(
            &FieldValue::Long(10),
            BinaryOp::NotEqual,
            &FieldValue::Null
        ));
        assert!(!eval_binary_op(
            &FieldValue::Null,
            BinaryOp::Equal,
            &FieldValue::Long(10)
        ));

        assert!(eval_binary_op(
            &FieldValue::String("a".to_string()),
            BinaryOp::LessThan,
            &FieldValue::String("b".to_string())
        ));
        assert!(eval_binary_op(
            &FieldValue::String("b".to_string()),
            BinaryOp::GreaterThan,
            &FieldValue::String("a".to_string())
        ));
        assert!(eval_binary_op(
            &FieldValue::String("a".to_string()),
            BinaryOp::LessOrEqual,
            &FieldValue::String("a".to_string())
        ));
        assert!(eval_binary_op(
            &FieldValue::String("b".to_string()),
            BinaryOp::GreaterOrEqual,
            &FieldValue::String("b".to_string())
        ));
        assert!(eval_binary_op(
            &FieldValue::String("a".to_string()),
            BinaryOp::NotEqual,
            &FieldValue::String("b".to_string())
        ));

        assert!(eval_binary_op(
            &FieldValue::Short(10),
            BinaryOp::Equal,
            &FieldValue::Short(10)
        ));
        assert!(eval_binary_op(
            &FieldValue::Short(10),
            BinaryOp::Equal,
            &FieldValue::Long(10)
        ));
        assert!(eval_binary_op(
            &FieldValue::Long(20),
            BinaryOp::GreaterThan,
            &FieldValue::Short(15)
        ));
        assert!(eval_binary_op(
            &FieldValue::Short(5),
            BinaryOp::LessThan,
            &FieldValue::Long(10)
        ));
        assert!(eval_binary_op(
            &FieldValue::Long(30),
            BinaryOp::Equal,
            &FieldValue::Short(30)
        ));
        assert!(!eval_binary_op(
            &FieldValue::String("a".to_string()),
            BinaryOp::Equal,
            &FieldValue::Long(1)
        ));
        assert!(!eval_num_op(10, BinaryOp::Like, 10));
        assert!(eval_num_op(10, BinaryOp::NotEqual, 20));

        assert!(match_like_pattern("abc", "a_c"));
        assert!(!match_like_pattern("a", "a_"));
        assert!(!match_like_pattern("ab", "ac"));
        assert!(match_like_pattern("hello", "hel%"));
        assert!(match_like_pattern("abcxyzdef", "abc%def"));
        assert!(!match_like_pattern("abcxyz", "abc%def"));
    }

    /// Verifies `sort_records` across multi-column `ORDER BY` terms and `QueryResult` trait impls.
    #[test]
    fn test_sort_records_multi_key_and_query_result_traits() {
        let schema = TableSchema::new("SortTest")
            .with_column(ColumnDef::new("S", DataType::Short))
            .with_column(ColumnDef::new("L", DataType::Long))
            .with_column(ColumnDef::new("Txt", DataType::String { max_len: 0 }));

        let mut sort_rows = vec![
            Record::with_fields(vec![
                FieldValue::Short(20),
                FieldValue::Null,
                FieldValue::String("b".to_string()),
            ]),
            Record::with_fields(vec![
                FieldValue::Short(10),
                FieldValue::Long(5),
                FieldValue::String("a".to_string()),
            ]),
            Record::with_fields(vec![
                FieldValue::Null,
                FieldValue::Long(1),
                FieldValue::String("a".to_string()),
            ]),
            Record::with_fields(vec![FieldValue::Null, FieldValue::Null, FieldValue::Null]),
            Record::with_fields(vec![
                FieldValue::Short(10),
                FieldValue::Long(5),
                FieldValue::String("a".to_string()),
            ]),
            Record::with_fields(vec![
                FieldValue::String("incompatible".to_string()),
                FieldValue::Long(5),
                FieldValue::Null,
            ]),
        ];

        let terms_desc = vec![
            OrderByTerm {
                column: crate::database::sql::ast::ColumnName("Txt".to_string()),
                direction: OrderDirection::Ascending,
            },
            OrderByTerm {
                column: crate::database::sql::ast::ColumnName("S".to_string()),
                direction: OrderDirection::Descending,
            },
            OrderByTerm {
                column: crate::database::sql::ast::ColumnName("L".to_string()),
                direction: OrderDirection::Ascending,
            },
        ];
        sort_records(&mut sort_rows, &terms_desc, &[&schema]);
        assert_eq!(sort_rows.len(), 6);

        let mut diff_type_rows = vec![
            Record::with_fields(vec![FieldValue::Short(1)]),
            Record::with_fields(vec![FieldValue::Long(2)]),
        ];
        let term_single = vec![OrderByTerm {
            column: crate::database::sql::ast::ColumnName("S".to_string()),
            direction: OrderDirection::Ascending,
        }];
        sort_records(&mut diff_type_rows, &term_single, &[&schema]);
        assert_eq!(diff_type_rows.len(), 2);

        let res_mod = QueryResult::Modified(10);
        assert_eq!(res_mod.clone(), res_mod);
        assert_ne!(res_mod, QueryResult::SchemaChanged);
        assert!(format!("{res_mod:?}").contains("Modified"));
        assert_eq!(
            QueryResult::SchemaChanged.clone(),
            QueryResult::SchemaChanged
        );
    }

    #[test]
    fn test_execute_drop_table_with_streams() {
        use crate::database::catalogs::TableSchema;
        use crate::database::column::{ColumnDef, DataType};
        use crate::database::sql::ast::{Statement, TableName};
        use crate::database::tables::record::{FieldValue, Record};

        let mut db = Database::default();

        drop(db.catalog.add_table(TableSchema {
            name: "StreamTable".to_string(),
            columns: vec![
                ColumnDef {
                    name: "Id".to_string(),
                    data_type: DataType::Long,
                    nullable: false,
                    primary_key: true,
                    localizable: false,
                },
                ColumnDef {
                    name: "Data".to_string(),
                    data_type: DataType::Stream,
                    nullable: false,
                    primary_key: false,
                    localizable: false,
                },
            ],
        }));

        db.tables.insert("StreamTable".to_string(), vec![]);

        let streams = Record::with_fields(vec![
            FieldValue::String("StreamTable.1".to_string()),
            FieldValue::Null,
        ]);
        db.tables
            .entry("_Streams".to_string())
            .or_default()
            .push(streams);

        let streams2 = Record::with_fields(vec![
            FieldValue::String("OtherTable.1".to_string()),
            FieldValue::Null,
        ]);
        db.tables
            .entry("_Streams".to_string())
            .or_default()
            .push(streams2);

        let streams3 = Record::with_fields(vec![FieldValue::Null, FieldValue::Null]);
        db.tables
            .entry("_Streams".to_string())
            .or_default()
            .push(streams3);

        let ast = Statement::DropTable {
            table: TableName("StreamTable".to_string()),
        };
        assert!(execute_statement(&mut db, &ast, &[]).is_ok());

        let s = db.tables.get("_Streams").cloned().unwrap_or_default();
        assert_eq!(s.len(), 2);
    }
    #[test]
    fn test_resolve_sql_value_column_no_context() {
        use crate::database::sql::ast::ColumnName;
        use crate::database::sql::ast::SqlValue;

        let val = SqlValue::Column(ColumnName("MyCol".to_string()));
        let mut idx = 0;
        let err = resolve_sql_value(&val, &[], &mut idx, None, None);
        assert!(err.is_err());

        // Test with context but missing column
        let schema = TableSchema::new("MyTable".to_string());
        let rec = Record::new();
        let schemas = [&schema];
        let err2 = resolve_sql_value(&val, &[], &mut idx, Some(&rec), Some(&schemas));
        assert!(err2.is_err());
    }

    #[test]
    fn test_drop_stream_table_without_streams_table() -> Result<()> {
        // Test dropping a table with a stream column when _Streams does not exist
        let mut db = LinkedDatabase::default();
        let create_sql = "CREATE TABLE StreamTab (StreamCol OBJECT) HOLD";
        crate::check!(execute_sql(&mut db, create_sql, &[]).is_ok());
        // db.tables doesn't have _Streams because we haven't inserted any streams.
        let drop_sql = "DROP TABLE StreamTab";
        crate::check_eq!(
            execute_sql(&mut db, drop_sql, &[]).as_ref(),
            Ok(&QueryResult::SchemaChanged)
        );
        crate::check!(execute_select_sql(&db, "SELECT `Unclosed", &[]).is_err());
        crate::check!(execute_select_sql(&db, "SELECT FROM", &[]).is_err());
        crate::check!(execute_select_sql(&db, "DROP TABLE Property", &[]).is_err());
        crate::check!(
            execute_select_sql(&db, "SELECT `Property`, `Value` FROM `Property`", &[]).is_ok()
        );

        // Virtual _Tables and _Columns queries
        crate::check_ne!(
            execute_select_sql(&db, "SELECT `Name` FROM `_Tables`", &[])?
                .into_rows()
                .len(),
            0
        );
        crate::check_eq!(
            execute_select_sql(
                &db,
                "SELECT `Table`, `Number`, `Name`, `Type` FROM `_Columns` WHERE `Table` = 'Property'",
                &[],
            )?
            .into_rows()
            .len(),
            2
        );

        // Empty _Columns override still synthesizes virtual _Columns rows
        db.tables.insert("_Columns".to_string(), Vec::new());
        crate::check_ne!(
            execute_select_sql(&db, "SELECT `Name` FROM `_Columns`", &[])?
                .into_rows()
                .len(),
            0
        );

        // Explicit _Tables override in db.tables
        db.add_record(
            "_Tables",
            Record::with_fields(vec![FieldValue::String("CustomTable".to_string())]),
        );
        crate::check_eq!(
            execute_select_sql(&db, "SELECT `Name` FROM `_Tables`", &[])?
                .into_rows()
                .len(),
            1
        );

        // Virtual _TransformView query and >< operator
        crate::check_eq!(
            execute_select_sql(&db, "SELECT * FROM `_TransformView`", &[])?
                .into_rows()
                .len(),
            0
        );
        crate::check_eq!(
            execute_select_sql(
                &db,
                "SELECT (Table, Number) FROM `_Columns` WHERE `Number` >< 1 AND `Table` >< 'Prop'",
                &[],
            )?
            .into_rows()
            .len(),
            1
        );
        Ok(())
    }

    /// Exercises `Record`-bound binary stream `INSERT`/`UPDATE` and `_Storages` DML on `db`.
    fn assert_record_bound_stream_and_storage_dml(db: &mut LinkedDatabase) {
        let mut param_rec = Record::with_fields(vec![
            FieldValue::String("s2.bin".to_string()),
            FieldValue::Stream(crate::database::tables::types::StringPoolId::NULL),
        ]);
        param_rec.set_stream_bytes(1, b"file_bytes_123".to_vec());
        assert_eq!(
            execute_sql_with_record(
                db,
                "INSERT INTO `_Streams` (`Name`, `Data`) VALUES (?, ?)",
                &param_rec
            ),
            Ok(QueryResult::Modified(1))
        );
        assert_eq!(
            db.embedded_cabinets.get("s2.bin").map(Vec::as_slice),
            Some(&b"file_bytes_123"[..])
        );

        let mut param_rec_positional = Record::with_fields(vec![
            FieldValue::String("s3.bin".to_string()),
            FieldValue::Stream(crate::database::tables::types::StringPoolId::NULL),
        ]);
        param_rec_positional.set_stream_bytes(1, b"positional_stream".to_vec());
        assert_eq!(
            execute_sql_with_record(
                db,
                "INSERT INTO `_Streams` VALUES (?, ?)",
                &param_rec_positional
            ),
            Ok(QueryResult::Modified(1))
        );
        assert_eq!(
            db.embedded_cabinets.get("s3.bin").map(Vec::as_slice),
            Some(&b"positional_stream"[..])
        );

        let mut upd_rec = Record::with_fields(vec![FieldValue::Stream(
            crate::database::tables::types::StringPoolId::NULL,
        )]);
        upd_rec.set_stream_bytes(0, b"updated_binary_bytes".to_vec());
        assert_eq!(
            execute_sql_with_record(
                db,
                "UPDATE `_Streams` SET `Data` = ? WHERE `Name` = 's2.bin'",
                &upd_rec
            ),
            Ok(QueryResult::Modified(1))
        );
        assert_eq!(
            db.embedded_cabinets.get("s2.bin").map(Vec::as_slice),
            Some(&b"updated_binary_bytes"[..])
        );

        assert_eq!(
            execute_sql(
                db,
                "INSERT INTO `_Storages` (`Name`, `Data`) VALUES ('st2.mst', 'inline_storage')",
                &[]
            ),
            Ok(QueryResult::Modified(1))
        );
        assert_eq!(
            db.embedded_storages.get("st2.mst").map(Vec::as_slice),
            Some(&b"inline_storage"[..])
        );
        assert_eq!(
            execute_sql(
                db,
                "UPDATE `_Storages` SET `Data` = 'updated_storage' WHERE `Name` = 'st2.mst'",
                &[]
            ),
            Ok(QueryResult::Modified(1))
        );
        assert_eq!(
            db.embedded_storages.get("st2.mst").map(Vec::as_slice),
            Some(&b"updated_storage"[..])
        );
        assert_eq!(
            execute_sql(
                db,
                "INSERT INTO `_Streams` (`Name`, `Data`) VALUES ('null_stream', NULL)",
                &[]
            ),
            Ok(QueryResult::Modified(1))
        );
        assert!(execute_sql(
            db,
            "INSERT INTO `_Streams` (`Name`, `Data`) VALUES (123, 'abc')",
            &[]
        )
        .is_err());
        assert!(execute_sql(db, "DELETE FROM `_Streams`", &[]).is_ok());
        assert!(db.embedded_cabinets.is_empty());
    }

    /// Exercises catalog-less virtual `_Streams`/`_Storages` synthesis and null-key edge cases.
    fn assert_virtual_stream_fallback_and_null_keys() {
        let mut bare_db = LinkedDatabase::default();
        bare_db.catalog.remove_table("_Streams");
        bare_db.catalog.remove_table("_Storages");
        assert!(execute_sql(
            &mut bare_db,
            "INSERT INTO `_Streams` (`Name`, `Data`) VALUES ('s1', 'v1')",
            &[]
        )
        .is_ok());
        assert!(execute_sql(
            &mut bare_db,
            "INSERT INTO `_Storages` (`Name`, `Data`) VALUES ('st1', 'v2')",
            &[]
        )
        .is_ok());

        let sel_rows = execute_select_sql(&bare_db, "SELECT `Name` FROM `_Streams`", &[])
            .map(QueryResult::into_rows)
            .unwrap_or_default();
        assert_eq!(sel_rows.len(), 1);
        assert_eq!(QueryResult::Modified(1).into_rows().len(), 0);
        assert_eq!(QueryResult::SchemaChanged.into_rows().len(), 0);

        let mut null_stream_db = LinkedDatabase::default();
        null_stream_db.tables.insert(
            "_Streams".to_string(),
            vec![Record::with_fields(vec![
                FieldValue::Null,
                FieldValue::String("a".to_string()),
            ])],
        );
        assert!(execute_sql(
            &mut null_stream_db,
            "UPDATE `_Streams` SET `Data` = 'b'",
            &[]
        )
        .is_ok());
        assert!(execute_sql(
            &mut null_stream_db,
            "DELETE FROM `_Streams` WHERE `Data` = 'b'",
            &[]
        )
        .is_ok());

        null_stream_db.tables.insert(
            "_Streams".to_string(),
            vec![Record::with_fields(vec![
                FieldValue::Null,
                FieldValue::String("c".to_string()),
            ])],
        );
        assert!(execute_sql(&mut null_stream_db, "DELETE FROM `_Streams`", &[]).is_ok());
    }

    /// Tests SQL `SELECT`, `INSERT`, `UPDATE`, and `DELETE` on virtual `_Streams` and `_Storages` tables.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if a valid virtual-table `SELECT` fails.
    #[test]
    fn test_virtual_streams_and_storages_sql_operations() -> Result<()> {
        let mut db = LinkedDatabase::default();
        db.embedded_cabinets
            .insert("s1.bin".to_string(), vec![0x11, 0x22, 0x33]);
        db.embedded_storages
            .insert("sub1.mst".to_string(), vec![0xAA, 0xBB]);

        let sel_streams =
            execute_select_sql(&db, "SELECT `Name`, `Data` FROM `_Streams`", &[])?.into_rows();
        crate::check_eq!(sel_streams.len(), 1);
        crate::check_eq!(
            crate::error::slice_get(&sel_streams, 0)?.get_stream_bytes(1),
            Some(&[0x11, 0x22, 0x33][..])
        );

        let sel_storages = execute_select_sql(
            &db,
            "SELECT `Data` FROM `_Storages` WHERE `Name` = 'sub1.mst'",
            &[],
        )?
        .into_rows();
        crate::check_eq!(sel_storages.len(), 1);
        crate::check_eq!(
            crate::error::slice_get(&sel_storages, 0)?.get_stream_bytes(0),
            Some(&[0xAA, 0xBB][..])
        );

        crate::check_eq!(
            execute_sql(
                &mut db,
                "UPDATE `_Streams` SET `Data` = 'new_payload' WHERE `Name` = 's1.bin'",
                &[]
            ),
            Ok(QueryResult::Modified(1))
        );
        crate::check_eq!(
            db.embedded_cabinets.get("s1.bin").map(Vec::as_slice),
            Some(&b"new_payload"[..])
        );
        crate::check_eq!(
            execute_sql(
                &mut db,
                "UPDATE `_Storages` SET `Data` = ? WHERE `Name` = 'sub1.mst'",
                &[FieldValue::Null]
            ),
            Ok(QueryResult::Modified(1))
        );

        let mut db_del = LinkedDatabase::default();
        db_del.embedded_cabinets.insert("a".to_string(), vec![1]);
        db_del.embedded_cabinets.insert("b".to_string(), vec![2]);
        crate::check_eq!(
            execute_sql(
                &mut db_del,
                "DELETE FROM `_Streams` WHERE `Name` = 'a'",
                &[]
            ),
            Ok(QueryResult::Modified(1))
        );
        crate::check!(!db_del.embedded_cabinets.contains_key("a"));
        crate::check!(db_del.embedded_cabinets.contains_key("b"));

        db_del.embedded_storages.insert("st1".to_string(), vec![9]);
        crate::check_eq!(
            execute_sql(&mut db_del, "DELETE FROM `_Storages`", &[]),
            Ok(QueryResult::Modified(1))
        );
        crate::check!(db_del.embedded_storages.is_empty());

        let temp_dir =
            std::env::temp_dir().join(format!("msi_sql_vtable_test_{}", std::process::id()));
        crate::check!(std::fs::create_dir_all(&temp_dir).is_ok());
        let stream_file = temp_dir.join("payload.bin");
        crate::check!(std::fs::write(&stream_file, b"secret_host_file_bytes").is_ok());
        let stream_path_str = stream_file.to_string_lossy().to_string();
        crate::check_eq!(
            execute_sql(
                &mut db,
                "INSERT INTO `_Streams` (`Name`, `Data`) VALUES (?, ?)",
                &[
                    FieldValue::String("literal_path.bin".to_string()),
                    FieldValue::String(stream_path_str.clone())
                ],
            ),
            Ok(QueryResult::Modified(1))
        );
        crate::check_eq!(
            db.embedded_cabinets
                .get("literal_path.bin")
                .map(Vec::as_slice),
            Some(stream_path_str.as_bytes()),
            "SQL string literal must never read host file contents"
        );

        assert_record_bound_stream_and_storage_dml(&mut db);
        assert_virtual_stream_fallback_and_null_keys();
        crate::check!(std::fs::remove_dir_all(&temp_dir).is_ok());
        Ok(())
    }

    /// Exercises `BTreeMap` PK probes (`Short`, `Long`, PK-less) in single-table `SELECT`.
    #[test]
    fn test_sql_pk_btree_probe_paths() -> Result<()> {
        let mut db = Database::default();
        let long_pk_schema = TableSchema::new("LongPk")
            .with_column(ColumnDef::new("Id", DataType::Long).primary_key())
            .with_column(ColumnDef::new("Payload", DataType::Stream).nullable());
        db.catalog.add_table(long_pk_schema)?;
        db.catalog.add_table(
            TableSchema::new("NoPk")
                .with_column(ColumnDef::new("Col", DataType::String { max_len: 32 })),
        )?;
        let mut stream_rec = Record::with_fields(vec![
            FieldValue::Long(42),
            FieldValue::String("blob".to_string()),
        ]);
        stream_rec.set_stream_bytes(1, vec![9, 8, 7]);
        db.add_record("LongPk", stream_rec);
        db.add_record(
            "NoPk",
            Record::with_fields(vec![FieldValue::String("x".to_string())]),
        );
        db.add_record(
            "Media",
            Record::with_fields(vec![
                FieldValue::Short(1),
                FieldValue::Long(10),
                FieldValue::Null,
                FieldValue::String("#cab1.cab".to_string()),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );

        crate::check_eq!(
            execute_select_sql(&db, "SELECT `Cabinet` FROM `Media` WHERE `DiskId` = 1", &[])?
                .into_rows()
                .len(),
            1
        );
        crate::check_eq!(
            execute_select_sql(&db, "SELECT `Id` FROM `LongPk` WHERE `Id` = 42", &[])?
                .into_rows()
                .len(),
            1
        );
        crate::check_eq!(
            execute_select_sql(&db, "SELECT `Col` FROM `NoPk` WHERE `Col` = 'x'", &[])?
                .into_rows()
                .len(),
            1
        );
        Ok(())
    }

    /// Exercises multi-table equi-join index probes and joined binary stream sideband preservation.
    #[test]
    fn test_sql_equi_join_and_stream_projection_paths() -> Result<()> {
        let mut db = Database::default();
        let long_pk_schema = TableSchema::new("LongPk")
            .with_column(ColumnDef::new("Id", DataType::Long).primary_key())
            .with_column(ColumnDef::new("Payload", DataType::Stream).nullable());
        db.catalog.add_table(long_pk_schema)?;
        let mut stream_rec = Record::with_fields(vec![
            FieldValue::Long(42),
            FieldValue::String("blob".to_string()),
        ]);
        stream_rec.set_stream_bytes(1, vec![9, 8, 7]);
        db.add_record("LongPk", stream_rec);
        db.add_record(
            "Media",
            Record::with_fields(vec![
                FieldValue::Short(1),
                FieldValue::Long(10),
                FieldValue::Null,
                FieldValue::String("#cab1.cab".to_string()),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        db.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String("CompA".to_string()),
                FieldValue::Null,
                FieldValue::String("TARGETDIR".to_string()),
                FieldValue::Short(0),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        db.add_record(
            "File",
            Record::with_fields(vec![
                FieldValue::String("FileA".to_string()),
                FieldValue::String("CompA".to_string()),
                FieldValue::String("a.exe".to_string()),
                FieldValue::Long(16),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Short(1),
            ]),
        );

        crate::check_eq!(
            execute_select_sql(
                &db,
                "SELECT `File.File` FROM `File`, `Component` WHERE `Component.Component` = `File.Component_`",
                &[]
            )?
            .into_rows()
            .len(),
            1
        );
        crate::check_eq!(
            execute_select_sql(
                &db,
                "SELECT `File.File` FROM `File`, `Component` WHERE `Component_` = `Component`",
                &[]
            )?
            .into_rows()
            .len(),
            1
        );
        let joined_stream = execute_select_sql(
            &db,
            "SELECT `LongPk.Payload` FROM `Media`, `LongPk` WHERE `Media.LastSequence` = 10",
            &[],
        )?
        .into_rows();
        crate::check_eq!(
            crate::error::slice_get(&joined_stream, 0)?.get_stream_bytes(0),
            Some(&[9, 8, 7][..])
        );
        Ok(())
    }

    /// Exercises composite-PK join fallback, dangling/short-record FKs, `_Tables` overrides, and user stream `UPDATE`.
    #[test]
    fn test_sql_join_fallbacks_tables_override_and_user_stream_update() -> Result<()> {
        let mut db = Database::default();
        let long_pk_schema = TableSchema::new("LongPk")
            .with_column(ColumnDef::new("Id", DataType::Long).primary_key())
            .with_column(ColumnDef::new("Payload", DataType::Stream).nullable());
        db.catalog.add_table(long_pk_schema)?;
        db.add_record(
            "LongPk",
            Record::with_fields(vec![FieldValue::Long(42), FieldValue::Null]),
        );
        db.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String("CompA".to_string()),
                FieldValue::Null,
                FieldValue::String("TARGETDIR".to_string()),
                FieldValue::Short(0),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        db.add_record(
            "File",
            Record::with_fields(vec![
                FieldValue::String("DanglingFile".to_string()),
                FieldValue::String("MissingComp".to_string()),
                FieldValue::String("b.exe".to_string()),
                FieldValue::Long(8),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Short(2),
            ]),
        );
        db.tables
            .entry("File".to_string())
            .or_default()
            .push(Record::with_fields(vec![FieldValue::String(
                "ShortFile".to_string(),
            )]));
        crate::check_eq!(
            execute_select_sql(
                &db,
                "SELECT `File.File` FROM `File`, `Component` WHERE `Component.Component` = `File.Component_`",
                &[]
            )?
            .into_rows()
            .len(),
            0
        );
        crate::check_eq!(
            execute_select_sql(
                &db,
                "SELECT `Component.Component` FROM `Component`, `FeatureComponents` WHERE `Component.Component` = `FeatureComponents.Component_`",
                &[]
            )?
            .into_rows()
            .len(),
            0
        );
        crate::check_eq!(
            execute_select_sql(
                &db,
                "SELECT `File.File` FROM `File`, `Component` WHERE `FileName` = `Directory_` AND `Component.Component` = `Component.Component`",
                &[]
            )?
            .into_rows()
            .len(),
            1
        );
        Ok(())
    }

    /// Exercises `_Tables` override synthesis and user-table binary stream/integer `UPDATE ?` bindings.
    #[test]
    fn test_sql_tables_override_and_user_stream_update() -> Result<()> {
        let mut db = Database::default();
        let long_pk_schema = TableSchema::new("LongPk")
            .with_column(ColumnDef::new("Id", DataType::Long).primary_key())
            .with_column(ColumnDef::new("Payload", DataType::Stream).nullable());
        db.catalog.add_table(long_pk_schema)?;
        db.add_record(
            "LongPk",
            Record::with_fields(vec![FieldValue::Long(42), FieldValue::Null]),
        );

        db.tables.insert("_Tables".to_string(), Vec::new());
        crate::check_ne!(
            execute_select_sql(&db, "SELECT `Name` FROM `_Tables`", &[])?
                .into_rows()
                .len(),
            0
        );
        db.tables.insert(
            "_Tables".to_string(),
            vec![Record::with_fields(vec![FieldValue::String(
                "ExplicitTbl".to_string(),
            )])],
        );
        crate::check_eq!(
            execute_select_sql(&db, "SELECT `Name` FROM `_Tables`", &[])?
                .into_rows()
                .len(),
            1
        );

        let mut user_stream_param = Record::with_fields(vec![FieldValue::String("s".to_string())]);
        user_stream_param.set_stream_bytes(0, vec![4, 5, 6]);
        crate::check_eq!(
            execute_sql_with_record(
                &mut db,
                "UPDATE `LongPk` SET `Payload` = ? WHERE `Id` = 42",
                &user_stream_param
            )?,
            QueryResult::Modified(1)
        );
        let non_stream_param = Record::with_fields(vec![FieldValue::Long(99)]);
        crate::check_eq!(
            execute_sql_with_record(
                &mut db,
                "UPDATE `LongPk` SET `Id` = ? WHERE `Id` = 42",
                &non_stream_param
            )?,
            QueryResult::Modified(1)
        );
        Ok(())
    }

    /// Exercises `_Streams` rename updates and `_Storages` duplicate/update/delete paths.
    #[test]
    fn test_virtual_streams_rename_and_storages_crud() -> Result<()> {
        let mut db = Database::default();
        db.embedded_cabinets.insert("old.bin".to_string(), vec![1]);
        db.embedded_storages.insert("st.mst".to_string(), vec![2]);
        let mut upd_rec = Record::with_fields(vec![FieldValue::String("ignored".to_string())]);
        upd_rec.set_stream_bytes(0, vec![5, 6]);
        crate::check_eq!(
            execute_sql_with_record(
                &mut db,
                "UPDATE `_Streams` SET `Name` = 'new.bin', `Data` = ?",
                &upd_rec
            )?,
            QueryResult::Modified(1)
        );
        crate::check_eq!(db.embedded_cabinets.get("new.bin"), Some(&vec![5, 6]));
        crate::check!(!db.embedded_cabinets.contains_key("old.bin"));
        crate::check_eq!(
            execute_sql(&mut db, "UPDATE `_Streams` SET `Name` = NULL", &[])?,
            QueryResult::Modified(1)
        );
        crate::check!(execute_sql(
            &mut db,
            "INSERT INTO `_Storages` (`Name`, `Data`) VALUES ('st.mst', 'dup')",
            &[]
        )
        .is_err());
        crate::check_eq!(
            execute_sql(&mut db, "UPDATE `_Storages` SET `Data` = 'v2'", &[])?,
            QueryResult::Modified(1)
        );
        crate::check_eq!(
            execute_sql(&mut db, "DELETE FROM `_Storages`", &[])?,
            QueryResult::Modified(1)
        );
        crate::check!(db.embedded_storages.is_empty());
        Ok(())
    }
}
