//! CFB container writer and column-major table serializer for [`Package`].
//!
//! Implements [`Package::to_bytes`] and [`Package::save`], synthesizing `_Tables`
//! and `_Columns` system catalogs, ordering rows by 16-bit primary keys, packing
//! `_StringPool` and `_StringData`, and writing embedded cabinets and storages.

use crate::cfb::{
    encode_msi_stream_name, CfbVersion, CfbWriter, StorageClsid, SUMMARY_INFORMATION_STREAM,
};
use crate::database::catalogs::{COLUMN_CATALOG_NAME, TABLE_CATALOG_NAME};
use crate::database::string_pool::{StringPool, CODEPAGE_ANSI_1252};
use crate::database::tables::record::{FieldValue, Record};
use crate::database::Database;
use crate::error::Result;
use crate::package::Package;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

/// Clones non-pseudo database tables and synthesizes `_Tables` and `_Columns` catalog rows.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "Bounded binary format or domain value fits within target integer width; Unsigned protocol or binary format width intentionally reinterpreted as signed integer"
)]
fn build_synthesized_tables(database: &Database) -> HashMap<String, Vec<Record>> {
    let mut synthesized: HashMap<String, Vec<Record>> = database.tables.clone();
    synthesized.retain(|k, v| {
        if k.starts_with('_') {
            !v.is_empty()
                && matches!(
                    k.as_str(),
                    "_Validation" | TABLE_CATALOG_NAME | COLUMN_CATALOG_NAME
                )
        } else {
            !v.is_empty() || database.catalog.get_table(k).is_some()
        }
    });

    let mut all_table_names: Vec<String> = synthesized.keys().cloned().collect();
    if !all_table_names.iter().any(|t| t == TABLE_CATALOG_NAME) {
        all_table_names.push(TABLE_CATALOG_NAME.to_string());
    }
    if !all_table_names.iter().any(|t| t == COLUMN_CATALOG_NAME) {
        all_table_names.push(COLUMN_CATALOG_NAME.to_string());
    }
    all_table_names.sort();
    all_table_names.dedup();

    let existing_table_entries: HashSet<String> = synthesized
        .get(TABLE_CATALOG_NAME)
        .map(|rows| {
            rows.iter()
                .filter_map(|r| r.get(0).map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let table_records = synthesized
        .entry(TABLE_CATALOG_NAME.to_string())
        .or_default();
    for tbl in &all_table_names {
        if tbl != TABLE_CATALOG_NAME
            && tbl != COLUMN_CATALOG_NAME
            && !existing_table_entries.contains(tbl)
        {
            table_records.push(Record::with_fields(vec![FieldValue::String(tbl.clone())]));
        }
    }

    let existing_col_tables: HashSet<String> = synthesized
        .get(COLUMN_CATALOG_NAME)
        .map(|rows| {
            rows.iter()
                .filter_map(|r| r.get(0).map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let col_records = synthesized
        .entry(COLUMN_CATALOG_NAME.to_string())
        .or_default();
    for tbl in &all_table_names {
        if tbl == TABLE_CATALOG_NAME
            || tbl == COLUMN_CATALOG_NAME
            || existing_col_tables.contains(tbl)
        {
            continue;
        }
        if let Some(schema) = database.catalog.get_table(tbl) {
            for (idx, col) in schema.columns.iter().enumerate() {
                let bitmask = col.to_bitmask();
                let column_number = idx.saturating_add(1) as i16;
                col_records.push(Record::with_fields(vec![
                    FieldValue::String(tbl.clone()),
                    FieldValue::Short(column_number),
                    FieldValue::String(col.name.clone()),
                    FieldValue::Short(bitmask as i16),
                ]));
            }
        }
    }

    synthesized
}

/// Compares two serialized physical row buffers across `pk_count` 16-bit little-endian primary keys.
fn compare_physical_pk_rows(a: &[u8], b: &[u8], pk_count: usize) -> Ordering {
    for i in 0..pk_count {
        let offset = i.saturating_mul(2);
        let val_a = crate::error::read_u16_le(a, offset);
        let val_b = crate::error::read_u16_le(b, offset);
        let order = val_a.cmp(&val_b);
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

/// Serializes all tables in `synthesized` into column-major byte streams while populating `pool`.
fn serialize_table_streams(
    database: &Database,
    synthesized: &HashMap<String, Vec<Record>>,
    pool: &mut StringPool,
) -> Result<Vec<(String, Vec<u8>)>> {
    let mut serialized_tables = Vec::new();
    for (tbl_name, records) in synthesized {
        if records.is_empty() {
            continue;
        }
        let Some(schema) = database.catalog.get_table(tbl_name) else {
            continue;
        };
        let layout = schema.physical_layout()?;
        let pk_count = schema.primary_keys().len();

        let mut row_byte_arrays = Vec::with_capacity(records.len());
        for rec in records {
            let mut normalized = rec.clone();
            for (col_idx, col) in schema.columns.iter().enumerate() {
                if col.data_type == crate::database::column::DataType::Stream
                    && matches!(normalized.get(col_idx), Some(FieldValue::Stream(_)))
                {
                    normalized.set(
                        col_idx,
                        FieldValue::Stream(crate::database::tables::types::StringPoolId::new(1)),
                    );
                }
            }
            row_byte_arrays.push(normalized.serialize(&layout, pool, 2)?);
        }
        row_byte_arrays.sort_unstable_by(|a, b| compare_physical_pk_rows(a, b, pk_count));

        let mut tbl_bytes = Vec::new();
        for (col_idx, col) in schema.columns.iter().enumerate() {
            let field_size = col.data_type.record_field_size(2);
            let offset: usize = schema
                .columns
                .get(..col_idx)
                .unwrap_or_default()
                .iter()
                .map(|prev| prev.data_type.record_field_size(2))
                .sum();
            for rb in &row_byte_arrays {
                tbl_bytes.extend_from_slice(
                    rb.get(offset..offset.saturating_add(field_size))
                        .unwrap_or_default(),
                );
            }
        }
        serialized_tables.push((tbl_name.clone(), tbl_bytes));
    }
    Ok(serialized_tables)
}

/// Serializes `pkg` into an in-memory Version 4 CFB binary container.
pub(crate) fn write_package_to_bytes(pkg: &Package) -> Result<Vec<u8>> {
    let mut pool = StringPool::new(CODEPAGE_ANSI_1252);
    let synthesized = build_synthesized_tables(&pkg.database);
    let serialized_tables = serialize_table_streams(&pkg.database, &synthesized, &mut pool)?;
    let (pool_bytes, data_bytes) = pool.serialize();

    let mut raw_table_streams = Vec::with_capacity(serialized_tables.len().saturating_add(2));
    raw_table_streams.push(("_StringPool".to_string(), pool_bytes));
    raw_table_streams.push(("_StringData".to_string(), data_bytes));
    raw_table_streams.extend(serialized_tables);

    let mut pending_streams: Vec<(String, Vec<u8>)> =
        Vec::with_capacity(raw_table_streams.len().saturating_add(1));
    for (tbl_name, tbl_bytes) in raw_table_streams {
        let enc_tbl_name = encode_msi_stream_name(&tbl_name, true)?;
        pending_streams.push((enc_tbl_name, tbl_bytes));
    }

    pending_streams.push((
        SUMMARY_INFORMATION_STREAM.to_string(),
        pkg.summary_info.to_bytes(),
    ));

    for (cab_name, cab_data) in &pkg.database.embedded_cabinets {
        let actual_name = cab_name.strip_prefix('#').unwrap_or(cab_name);
        let enc_name =
            encode_msi_stream_name(actual_name, false).unwrap_or_else(|_| actual_name.to_string());
        pending_streams.push((enc_name, cab_data.clone()));
    }

    for (st_name, st_data) in &pkg.database.embedded_storages {
        let clean_name = st_name.trim_start_matches(':');
        let encoded =
            encode_msi_stream_name(clean_name, false).unwrap_or_else(|_| clean_name.to_string());
        pending_streams.push((format!(":{encoded}"), st_data.clone()));
    }

    let mut cfb_writer = CfbWriter::new(CfbVersion::V4).with_root_clsid(StorageClsid::MsiPackage);
    for (stream_name, stream_bytes) in &pending_streams {
        cfb_writer.add_stream(stream_name, stream_bytes)?;
    }

    Ok(cfb_writer.build())
}

/// Serializes `pkg` and writes the resulting CFB bytes to `path`.
pub(crate) fn save_package_file(pkg: &Package, path: &Path) -> Result<()> {
    let bytes = write_package_to_bytes(pkg)?;
    fs::write(path, bytes)?;
    Ok(())
}
