//! CFB container reader and table/catalog deserializer for [`Package`].
//!
//! Implements [`Package::from_bytes`] and [`Package::open`], decoding `_StringPool`,
//! `_StringData`, `_Columns`, column-major MSI table streams, embedded cabinets,
//! and nested sub-storages into a canonical [`Database`].

use crate::cfb::directory::ObjectType;
use crate::cfb::{decode_msi_stream_name, CfbReader, SUMMARY_INFORMATION_STREAM};
use crate::database::catalogs::{TableSchema, COLUMN_CATALOG_NAME, TABLE_CATALOG_NAME};
use crate::database::column::{ColumnDef, DataType};
use crate::database::physical::{LogicalIndex, PhysicalIndex};
use crate::database::string_pool::{StringPool, CODEPAGE_ANSI_1252};
use crate::database::summary_info::SummaryInfo;
use crate::database::tables::record::{FieldValue, Record};
use crate::database::Database;
use crate::error::{MsiError, Result};
use crate::package::metadata::resolve_loaded_metadata;
use crate::package::Package;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Intermediate classification of root CFB entries inside an `.msi` container.
struct ClassifiedCfbStreams {
    /// Raw `_StringPool` stream bytes, if present.
    pool_bytes: Option<Vec<u8>>,
    /// Raw `_StringData` stream bytes, if present.
    data_bytes: Option<Vec<u8>>,
    /// Pairs of `(decoded_table_name, raw_cfb_entry_name)` for `!`-prefixed table streams.
    table_streams: Vec<(String, String)>,
    /// Non-table binary streams (`_Streams` / embedded cabinets).
    embedded_cabinets: HashMap<String, Vec<u8>>,
    /// Nested CFB sub-storages and `:`-prefixed storage streams (`_Storages`).
    embedded_storages: HashMap<String, Vec<u8>>,
}

/// Classifies and extracts root-level streams and sub-storages from a [`CfbReader`].
fn classify_cfb_entries(reader: &CfbReader) -> Result<ClassifiedCfbStreams> {
    let mut pool_bytes = None;
    let mut data_bytes = None;
    let mut table_streams = Vec::new();
    let mut embedded_cabinets = HashMap::new();
    let mut embedded_storages = HashMap::new();

    for entry in reader.entries() {
        let entry_name = entry.name();
        if entry_name.is_empty()
            || entry_name == SUMMARY_INFORMATION_STREAM
            || entry_name == "Root Entry"
        {
            continue;
        }

        let (decoded_name, is_table) = decode_msi_stream_name(entry_name).unwrap_or_default();
        let target_name = if decoded_name.is_empty() {
            entry_name.to_string()
        } else {
            decoded_name
        };

        if target_name == "_StringPool" {
            pool_bytes = Some(reader.read_stream(entry_name)?);
        } else if target_name == "_StringData" {
            data_bytes = Some(reader.read_stream(entry_name)?);
        } else if is_table {
            table_streams.push((target_name, entry_name.to_string()));
        } else if entry.object_type() == ObjectType::Storage {
            let st_data = reader.extract_sub_storage(entry_name)?;
            embedded_storages.insert(target_name, st_data);
        } else if let Some(storage_name) = target_name.strip_prefix(':') {
            let st_data = reader.read_stream(entry_name)?;
            embedded_storages.insert(storage_name.to_string(), st_data);
        } else {
            let st_data = reader.read_stream(entry_name)?;
            embedded_cabinets.insert(target_name, st_data);
        }
    }

    Ok(ClassifiedCfbStreams {
        pool_bytes,
        data_bytes,
        table_streams,
        embedded_cabinets,
        embedded_storages,
    })
}

/// Collects the column-major `_Columns` row record at `row_idx`.
///
/// # Arguments
///
/// * `col_data` - Raw `!\x40_Columns` stream bytes.
/// * `row_idx` - Zero-based row index.
/// * `num_rows` - Total number of rows in `_Columns`.
/// * `sref_size` - String pool reference width (`2` or `3` bytes).
///
/// # Returns
///
/// Assembled row buffer of length `2 * sref_size + 4`.
fn gather_columns_row_bytes(
    col_data: &[u8],
    row_idx: usize,
    num_rows: usize,
    sref_size: usize,
) -> Vec<u8> {
    let widths = [sref_size, 2_usize, sref_size, 2_usize];
    let mut row_buf = Vec::with_capacity(sref_size.saturating_mul(2).saturating_add(4));
    let mut col_start = 0_usize;
    for width in widths {
        let src_off = col_start.saturating_add(row_idx.saturating_mul(width));
        for b_idx in 0..width {
            row_buf.push(
                col_data
                    .get(src_off.saturating_add(b_idx))
                    .copied()
                    .unwrap_or(0),
            );
        }
        col_start = col_start.saturating_add(num_rows.saturating_mul(width));
    }
    row_buf
}

/// Parses the `_Columns` system catalog stream and upserts dynamic table schemas in `database`.
///
/// # Arguments
///
/// * `reader` - Open [`CfbReader`].
/// * `columns_stream_name` - Encoded `_Columns` stream name.
/// * `pool` - Decoded [`StringPool`].
/// * `database` - Mutable [`Database`] whose catalog is populated.
///
/// # Returns
///
/// `Ok(())` when `_Columns` has been decoded.
///
/// # Errors
///
/// Returns [`MsiError`] if reading `_Columns` fails or a row is malformed.
#[allow(
    clippy::cast_sign_loss,
    reason = "Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
)]
fn populate_schemas_from_columns_catalog(
    reader: &CfbReader,
    columns_stream_name: &str,
    pool: &StringPool,
    database: &mut Database,
) -> Result<()> {
    let sref_size = pool.string_ref_size();
    let col_data = reader.read_stream(columns_stream_name)?;
    let columns_schema = TableSchema::new(COLUMN_CATALOG_NAME)
        .with_column(ColumnDef::new("Table", DataType::String { max_len: 64 }).primary_key())
        .with_column(ColumnDef::new("Number", DataType::Short).primary_key())
        .with_column(ColumnDef::new("Name", DataType::String { max_len: 64 }).nullable())
        .with_column(ColumnDef::new("Type", DataType::Short));

    let rec_size = columns_schema.row_record_size(sref_size);
    let layout = columns_schema.physical_layout().unwrap_or_default();
    if col_data.len().checked_rem(rec_size).unwrap_or(0) != 0 {
        return Err(MsiError::CfbCorrupted {
            offset: 0,
            reason: format!(
                "Table '_Columns' stream length ({}) is not a multiple of record size ({rec_size})",
                col_data.len()
            ),
        });
    }

    let mut grouped_columns: HashMap<String, Vec<(i16, ColumnDef)>> = HashMap::new();
    let num_rows = col_data.len().checked_div(rec_size).unwrap_or(0);
    for row_idx in 0..num_rows {
        let row_buf = gather_columns_row_bytes(&col_data, row_idx, num_rows, sref_size);

        let Ok(rec) = Record::deserialize(&row_buf, &layout, pool, sref_size) else {
            continue;
        };

        let (
            Some(FieldValue::String(tbl)),
            Some(FieldValue::Short(num)),
            Some(FieldValue::String(col_name)),
            Some(FieldValue::Short(col_type_raw)),
        ) = (rec.get(0), rec.get(1), rec.get(2), rec.get(3))
        else {
            return Err(MsiError::CfbCorrupted {
                offset: 0,
                reason: "Malformed _Columns table".into(),
            });
        };

        if let Ok(col_def) = ColumnDef::from_bitmask(col_name, *col_type_raw as u16) {
            grouped_columns
                .entry(tbl.clone())
                .or_default()
                .push((*num, col_def));
        }
    }

    for (tbl, mut cols) in grouped_columns {
        cols.sort_by_key(|(num, _)| *num);
        let has_pk = cols.iter().any(|(_, c)| c.primary_key);
        let fallback_pks: Vec<String> = if has_pk {
            Vec::new()
        } else {
            database
                .catalog
                .get_table(&tbl)
                .map(|existing| {
                    existing
                        .primary_keys()
                        .into_iter()
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut schema = TableSchema::new(&tbl);
        let default_first_pk = !has_pk && fallback_pks.is_empty();
        for (col_idx, (_, mut col_def)) in cols.into_iter().enumerate() {
            if !has_pk
                && ((default_first_pk && col_idx == 0)
                    || fallback_pks.iter().any(|pk| pk == &col_def.name))
            {
                col_def.primary_key = true;
            }
            schema = schema.with_column(col_def);
        }
        database.catalog.upsert_table(schema);
    }

    Ok(())
}

/// Attaches binary stream payloads (`Binary.<pk>` / `Icon.<pk>`) to `DataType::Stream` columns on `rec`.
fn attach_record_streams(
    table_name: &str,
    schema: &TableSchema,
    embedded_cabinets: &HashMap<String, Vec<u8>>,
    rec: &mut Record,
) {
    let Some(pk) = rec.get_str(0).filter(|s| !s.is_empty()).map(str::to_string) else {
        return;
    };
    for (col_idx, col) in schema.columns.iter().enumerate() {
        if col.data_type == DataType::Stream {
            let qualified = format!("{table_name}.{pk}");
            if let Some(bytes) = embedded_cabinets
                .get(&qualified)
                .or_else(|| embedded_cabinets.get(&pk))
            {
                rec.set_stream_bytes(col_idx, bytes.clone());
            }
        }
    }
}

/// Deserializes all column-major MSI table streams into `database`.
fn deserialize_table_streams(
    reader: &CfbReader,
    table_streams: &[(String, String)],
    pool: &StringPool,
    database: &mut Database,
) -> Result<()> {
    let sref_size = pool.string_ref_size();
    for (table_name, stream_name) in table_streams {
        let Some(schema) = database.catalog.get_table(table_name).cloned() else {
            continue;
        };
        let layout = schema.physical_layout().unwrap_or_default();
        let row_size = schema.row_record_size(sref_size);
        let table_bytes = reader.read_stream(stream_name)?;
        if table_bytes.len().checked_rem(row_size) != Some(0) {
            return Err(MsiError::CfbCorrupted {
                offset: 0,
                reason: format!(
                    "Table '{table_name}' stream length ({}) is not a multiple of record size ({row_size})",
                    table_bytes.len()
                ),
            });
        }

        let num_records = table_bytes.len().checked_div(row_size).unwrap_or(0);
        let mut records =
            vec![Record::with_fields(vec![FieldValue::Null; schema.columns.len()]); num_records];

        let mut offset = 0_usize;
        for physical_idx in 0..schema.columns.len() {
            let logical_idx = layout
                .logical_index(PhysicalIndex(physical_idx))
                .unwrap_or(LogicalIndex(0))
                .0;
            let col = crate::error::slice_get(&schema.columns, logical_idx)?;
            let field_size = col.data_type.record_field_size(sref_size);

            for rec in records.iter_mut().take(num_records) {
                let chunk = table_bytes
                    .get(offset..offset.saturating_add(field_size))
                    .unwrap_or_default();
                if let Ok(val) = Record::deserialize_field(chunk, col, pool, sref_size) {
                    crate::error::slice_set(rec.fields_mut(), logical_idx, val);
                }
                offset = offset.saturating_add(field_size);
            }
        }

        if table_name == TABLE_CATALOG_NAME {
            for rec in &records {
                if let Some(FieldValue::String(listed_tbl)) = rec.get(0) {
                    database.tables.entry(listed_tbl.clone()).or_default();
                }
            }
        }

        for mut rec in records {
            attach_record_streams(table_name, &schema, &database.embedded_cabinets, &mut rec);
            database.add_record(table_name, rec);
        }
    }
    Ok(())
}

/// Deserializes an MSI [`Package`] from an in-memory byte slice containing a CFB container.
pub(crate) fn read_package_from_bytes(bytes: &[u8]) -> Result<Package> {
    let reader = CfbReader::new(bytes)?;

    let mut summary_info = SummaryInfo::default();
    if let Ok(data) = reader.read_stream(SUMMARY_INFORMATION_STREAM) {
        if let Ok(si) = SummaryInfo::parse(&data) {
            summary_info = si;
        }
    }

    let classified = classify_cfb_entries(&reader)?;
    let pool = match (&classified.pool_bytes, &classified.data_bytes) {
        (Some(pb), Some(db)) => StringPool::deserialize(pb, db)?,
        _ => StringPool::new(CODEPAGE_ANSI_1252),
    };

    let mut database = Database {
        embedded_storages: classified.embedded_storages,
        summary_info: summary_info.clone(),
        embedded_cabinets: classified.embedded_cabinets,
        ..Database::default()
    };

    if let Some((_, columns_stream_name)) = classified
        .table_streams
        .iter()
        .find(|(name, _)| name == COLUMN_CATALOG_NAME)
    {
        populate_schemas_from_columns_catalog(&reader, columns_stream_name, &pool, &mut database)?;
    }

    deserialize_table_streams(&reader, &classified.table_streams, &pool, &mut database)?;
    let metadata = resolve_loaded_metadata(&database, &summary_info);
    Ok(Package::new(
        metadata,
        database,
        summary_info,
        HashMap::new(),
    ))
}

/// Loads and parses an MSI [`Package`] from a file on disk.
pub(crate) fn open_package_file(path: &Path) -> Result<Package> {
    let bytes = fs::read(path)?;
    read_package_from_bytes(&bytes)
}
