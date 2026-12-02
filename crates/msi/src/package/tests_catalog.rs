//! Unit tests for `_Columns` catalog deserialization, primary-key row ordering, and canonical `_Streams` SQL sync.

use crate::cfb::{encode_msi_stream_name, CfbVersion, CfbWriter};
use crate::database::catalogs::{TableSchema, COLUMN_CATALOG_NAME};
use crate::database::column::{ColumnDef, DataType};
use crate::database::physical::{LogicalIndex, PhysicalIndex, PhysicalTableLayout};
use crate::database::sql::{execute_select_sql, execute_sql, execute_sql_with_record, QueryResult};
use crate::database::string_pool::{StringPool, CODEPAGE_ANSI_1252, CODEPAGE_UTF8};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use crate::package::{Package, PackageBuilder, ProductVersion};
use std::collections::HashMap;
use std::fs;

/// Transposes serialized row buffers into MSI column-major binary stream layout.
fn transpose_table(rows: &[Vec<u8>], layout: &PhysicalTableLayout<'_>) -> Vec<u8> {
    if rows.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for physical_idx in 0..layout.columns().len() {
        let logical_idx = layout
            .logical_index(PhysicalIndex(physical_idx))
            .unwrap_or(LogicalIndex(0))
            .0;
        let field_size = layout
            .columns()
            .get(logical_idx)
            .map_or(0, |col| col.data_type.record_field_size(2));
        let offset: usize = (0..physical_idx)
            .map(|i| {
                let prev_logical = layout
                    .logical_index(PhysicalIndex(i))
                    .unwrap_or(LogicalIndex(0))
                    .0;
                layout
                    .columns()
                    .get(prev_logical)
                    .map_or(0, |c| c.data_type.record_field_size(2))
            })
            .sum();
        for row in rows {
            out.extend_from_slice(
                row.get(offset..offset.saturating_add(field_size))
                    .unwrap_or_default(),
            );
        }
    }
    out
}

/// Verifies `_Columns` deserialization handles malformed rows, invalid bitmasks, and `Property` edge cases.
#[test]
#[allow(
    clippy::cast_possible_wrap,
    reason = "Unsigned protocol or binary format width intentionally reinterpreted as signed integer"
)]
fn test_package_columns_and_properties_edge_cases() -> Result<()> {
    let mut pool = StringPool::new(CODEPAGE_ANSI_1252);
    let columns_schema = TableSchema::new(COLUMN_CATALOG_NAME)
        .with_column(ColumnDef::new("Table", DataType::String { max_len: 64 }).primary_key())
        .with_column(ColumnDef::new("Number", DataType::Short).primary_key())
        .with_column(ColumnDef::new("Name", DataType::String { max_len: 64 }).nullable())
        .with_column(ColumnDef::new("Type", DataType::Short));
    let col_layout = columns_schema.physical_layout()?;
    crate::check_eq!(transpose_table(&[], &col_layout).len(), 0);

    let valid_col1 = ColumnDef::new("ValidCol1", DataType::String { max_len: 64 });
    let valid_col2 = ColumnDef::new("ValidCol2", DataType::Short);
    let prop_col1 = ColumnDef::new("Property", DataType::String { max_len: 72 }).primary_key();
    let prop_col2 = ColumnDef::new("Value", DataType::String { max_len: 0 }).nullable();

    let mut col_rows = vec![vec![0xFF; 8]];
    for rec in [
        Record::with_fields(vec![
            FieldValue::String("DummyTbl".to_string()),
            FieldValue::Short(2),
            FieldValue::String("ColErr".to_string()),
            FieldValue::Short(0x0400 | 0x0800),
        ]),
        Record::with_fields(vec![
            FieldValue::String("CustomTbl".to_string()),
            FieldValue::Short(2),
            FieldValue::String(valid_col1.name.clone()),
            FieldValue::Short(valid_col1.to_bitmask() as i16),
        ]),
        Record::with_fields(vec![
            FieldValue::String("CustomTbl".to_string()),
            FieldValue::Short(1),
            FieldValue::String(valid_col2.name.clone()),
            FieldValue::Short(valid_col2.to_bitmask() as i16),
        ]),
        Record::with_fields(vec![
            FieldValue::String("Property".to_string()),
            FieldValue::Short(1),
            FieldValue::String(prop_col1.name.clone()),
            FieldValue::Short(prop_col1.to_bitmask() as i16),
        ]),
        Record::with_fields(vec![
            FieldValue::String("Property".to_string()),
            FieldValue::Short(2),
            FieldValue::String(prop_col2.name.clone()),
            FieldValue::Short(prop_col2.to_bitmask() as i16),
        ]),
    ] {
        col_rows.push(rec.serialize(&col_layout, &mut pool, 2)?);
    }
    let col_bytes = transpose_table(&col_rows, &col_layout);

    let prop_schema = TableSchema::new("Property")
        .with_column(prop_col1)
        .with_column(prop_col2);
    let prop_layout = prop_schema.physical_layout()?;
    let mut prop_rows = Vec::new();
    for (k, v) in [
        ("ProductVersion", Some("invalid-version-string")),
        ("UNRECOGNIZED_PROPERTY", Some("some_value")),
        ("NullValProp", None),
        ("", Some("empty_prop_val")),
    ] {
        let rec = Record::with_fields(vec![
            FieldValue::String(k.to_string()),
            v.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
        ]);
        prop_rows.push(rec.serialize(&prop_layout, &mut pool, 2)?);
    }
    let prop_bytes = transpose_table(&prop_rows, &prop_layout);

    let custom_schema = TableSchema::new("CustomTbl")
        .with_column(valid_col2)
        .with_column(valid_col1);
    let mut custom_rows = vec![
        Record::with_fields(vec![
            FieldValue::Short(42),
            FieldValue::String("Hello".to_string()),
        ])
        .serialize(&custom_schema.physical_layout()?, &mut pool, 2)?,
        vec![42, 0, 0xFF, 0xFF],
    ];
    let custom_bytes = transpose_table(&custom_rows, &custom_schema.physical_layout()?);
    custom_rows.clear();

    let mut writer = CfbWriter::new(CfbVersion::V4);
    let (pool_bytes, data_bytes) = pool.serialize();
    let col_cat_stream = encode_msi_stream_name(COLUMN_CATALOG_NAME, true)?;
    writer.add_stream(&encode_msi_stream_name("_StringPool", true)?, &pool_bytes)?;
    writer.add_stream(&encode_msi_stream_name("_StringData", true)?, &data_bytes)?;
    writer.add_stream(&col_cat_stream, &col_bytes)?;
    writer.add_stream(&encode_msi_stream_name("Property", true)?, &prop_bytes)?;
    writer.add_stream(&encode_msi_stream_name("CustomTbl", true)?, &custom_bytes)?;

    let pkg = Package::from_bytes(&writer.build())?;
    crate::check!(pkg.database().catalog.get_table("CustomTbl").is_some());
    crate::check_eq!(pkg.metadata().version(), ProductVersion::new(1, 0, 0));
    Ok(())
}

/// Verifies malformed `_Columns` rows (null fields or duplicate table schemas) fail cleanly.
#[test]
fn test_package_open_with_malformed_or_invalid_columns() -> Result<()> {
    let columns_schema = TableSchema::new(COLUMN_CATALOG_NAME)
        .with_column(ColumnDef::new("Table", DataType::String { max_len: 64 }).primary_key())
        .with_column(ColumnDef::new("Number", DataType::Short).primary_key())
        .with_column(ColumnDef::new("Name", DataType::String { max_len: 64 }).nullable())
        .with_column(ColumnDef::new("Type", DataType::Short));
    let col_layout = columns_schema.physical_layout()?;

    // Case 1: Null column Name in _Columns -> CfbCorrupted("Malformed _Columns table")
    let mut pool1 = StringPool::new(CODEPAGE_UTF8);
    let null_name_rec = Record::with_fields(vec![
        FieldValue::String("MalformedTbl".to_string()),
        FieldValue::Short(1),
        FieldValue::Null,
        FieldValue::Short(0x0400),
    ]);
    let null_name_bytes = null_name_rec.serialize(&col_layout, &mut pool1, 2)?;
    let (p1, d1) = pool1.serialize();
    let mut w1 = CfbWriter::new(CfbVersion::V3);
    let col_cat_stream = encode_msi_stream_name(COLUMN_CATALOG_NAME, true)?;
    w1.add_stream(&encode_msi_stream_name("_StringPool", true)?, &p1)?;
    w1.add_stream(&encode_msi_stream_name("_StringData", true)?, &d1)?;
    w1.add_stream(&col_cat_stream, &null_name_bytes)?;

    let temp_dir = tempfile::tempdir()?;
    let path = temp_dir.path().join("malformed_cols.msi");
    fs::write(&path, w1.build())?;
    crate::check!(Package::open(&path).is_err());

    // Case 2: Stream primary key fails schema.physical_layout()? in Package::to_bytes, and mismatched record fails rec.serialize()?
    let mut pkg_bad_layout = Package::default();
    let bad_schema = TableSchema::new("BadStreamPk")
        .with_column(ColumnDef::new("S", DataType::Stream).primary_key());
    pkg_bad_layout
        .database_mut()
        .catalog
        .add_table(bad_schema)?;
    pkg_bad_layout.database_mut().tables.insert(
        "BadStreamPk".to_string(),
        vec![Record::with_fields(vec![FieldValue::Short(1)])],
    );
    crate::check!(pkg_bad_layout.to_bytes().is_err());

    let mut pkg_bad_rec = Package::default();
    pkg_bad_rec.database_mut().tables.insert(
        "Property".to_string(),
        vec![Record::with_fields(vec![FieldValue::Null])],
    );
    crate::check!(pkg_bad_rec.to_bytes().is_err());
    Ok(())
}

/// Verifies `_Columns` physical ordering, composite primary-key sorting, and empty `Media.Cabinet` handling.
#[test]
fn test_package_columns_layout_and_composite_pk_sorting() -> Result<()> {
    let mut pkg = PackageBuilder::default()
        .product_name("CompositePkTest")
        .manufacturer("Mfg")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{11111111-1111-1111-1111-111111111111}")
        .build()?;

    let custom_schema = TableSchema::new("LayoutTest")
        .with_column(ColumnDef::new("Value", DataType::String { max_len: 255 }).nullable())
        .with_column(ColumnDef::new("Name", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Id", DataType::Short));
    pkg.database_mut().catalog.add_table(custom_schema)?;
    pkg.database_mut().tables.insert(
        "LayoutTest".to_string(),
        vec![Record::with_fields(vec![
            FieldValue::String("TestValue".to_string()),
            FieldValue::String("TestName".to_string()),
            FieldValue::Short(1),
        ])],
    );

    let two_pks_schema = TableSchema::new("TwoPKs")
        .with_column(ColumnDef::new("PK1", DataType::String { max_len: 32 }).primary_key())
        .with_column(ColumnDef::new("PK2", DataType::String { max_len: 32 }).primary_key())
        .with_column(ColumnDef::new("Val", DataType::String { max_len: 32 }).nullable());
    pkg.database_mut().catalog.add_table(two_pks_schema)?;
    for pk2 in ["B", "A", "A"] {
        pkg.database_mut().add_record(
            "TwoPKs",
            Record::with_fields(vec![
                FieldValue::String("Same".to_string()),
                FieldValue::String(pk2.to_string()),
                FieldValue::Null,
            ]),
        );
    }

    // Empty and Null Media.Cabinet rows leave word_count bit 1 unset (0)
    pkg.database_mut().add_record(
        "Media",
        Record::with_fields(vec![
            FieldValue::Short(1),
            FieldValue::Short(1),
            FieldValue::Null,
            FieldValue::String(String::new()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    pkg.database_mut().add_record(
        "Media",
        Record::with_fields(vec![
            FieldValue::Short(2),
            FieldValue::Short(2),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    let rebuilt = Package::from_database(pkg.database().clone(), HashMap::default());
    crate::check_eq!(rebuilt.summary_info().word_count, Some(0));

    let reloaded = Package::from_bytes(&pkg.to_bytes()?)?;
    let rows = reloaded.database().get_records("TwoPKs");
    crate::check_eq!(rows.len(), 3);
    // "B" is interned first (pool ID 1) before "A" (pool ID 2), so physical 16-bit PK ordering places "B" first
    crate::check_eq!(
        crate::error::slice_get(rows, 0)?.get(1),
        Some(&FieldValue::String("B".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(rows, 1)?.get(1),
        Some(&FieldValue::String("A".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(rows, 2)?.get(1),
        Some(&FieldValue::String("A".to_string()))
    );

    let mut layout_test_cols: Vec<(String, i16)> = reloaded
        .database()
        .get_records(COLUMN_CATALOG_NAME)
        .iter()
        .filter_map(|rec| match (rec.get(0), rec.get(1), rec.get(2)) {
            (
                Some(FieldValue::String(t)),
                Some(&FieldValue::Short(num)),
                Some(FieldValue::String(name)),
            ) if t == "LayoutTest" => Some((name.clone(), num)),
            _ => None,
        })
        .collect();
    layout_test_cols.sort_by_key(|(_, num)| *num);
    crate::check_eq!(
        layout_test_cols,
        vec![
            ("Value".to_string(), 1),
            ("Name".to_string(), 2),
            ("Id".to_string(), 3),
        ]
    );
    Ok(())
}

/// Verifies `Package::get_embedded_cabinet` and SQL `_Streams` share a single canonical store.
#[test]
fn test_canonical_package_and_sql_streams_store() -> Result<()> {
    let mut pkg = Package::builder()
        .product_name("StreamSync")
        .manufacturer("Contoso")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{11111111-1111-1111-1111-111111111111}")
        .build()?;

    pkg.add_embedded_cabinet("#cab1.cab", b"MSCF_ONE".to_vec());
    let sel1 = execute_select_sql(pkg.database(), "SELECT `Name` FROM `_Streams`", &[])?;
    crate::check_eq!(
        sel1,
        QueryResult::Select {
            columns: vec!["Name".to_string()],
            rows: vec![Record::with_fields(vec![FieldValue::String(
                "#cab1.cab".to_string()
            )])],
        }
    );

    let mut param_rec = Record::with_fields(vec![
        FieldValue::String("#cab2.cab".to_string()),
        FieldValue::String("stream".to_string()),
    ]);
    param_rec.set_stream_bytes(1, b"MSCF_TWO".to_vec());
    crate::check_eq!(
        execute_sql_with_record(
            pkg.database_mut(),
            "INSERT INTO `_Streams` (`Name`, `Data`) VALUES (?, ?)",
            &param_rec
        ),
        Ok(QueryResult::Modified(1))
    );
    crate::check_eq!(pkg.get_embedded_cabinet("cab2.cab"), Some(&b"MSCF_TWO"[..]));
    crate::check!(execute_sql_with_record(
        pkg.database_mut(),
        "INSERT INTO `_Streams` (`Name`, `Data`) VALUES (?, ?)",
        &param_rec
    )
    .is_err());

    crate::check_eq!(
        execute_sql(
            pkg.database_mut(),
            "DELETE FROM `_Streams` WHERE `Name` = '#cab1.cab'",
            &[]
        ),
        Ok(QueryResult::Modified(1))
    );
    crate::check_eq!(pkg.get_embedded_cabinet("#cab1.cab"), None);
    crate::check_eq!(
        pkg.get_embedded_cabinet("#cab2.cab"),
        Some(&b"MSCF_TWO"[..])
    );
    Ok(())
}

/// Verifies reader primary-key fallback when `_Columns` omits the PK bit, empty `_Tables` entries, and corrupt stream length errors.
#[test]
fn test_reader_fallback_primary_keys_and_corrupt_stream_length() -> Result<()> {
    // Exercise reader fallback_pks (when _Columns lacks PK bit), empty Binary PK, empty _Tables row, and corrupt table row length
    let mut pool = StringPool::new(CODEPAGE_ANSI_1252);
    let p_prop = u16::try_from(pool.add_string("Property")).unwrap_or(0);
    let p_val = u16::try_from(pool.add_string("Value")).unwrap_or(0);
    let p_bin = u16::try_from(pool.add_string("Binary")).unwrap_or(0);
    let p_name = u16::try_from(pool.add_string("Name")).unwrap_or(0);
    let p_data = u16::try_from(pool.add_string("Data")).unwrap_or(0);
    let (pool_bytes, data_bytes) = pool.serialize();

    let tables_stream_name = encode_msi_stream_name("_Tables", true)?;
    let cols_stream_name = encode_msi_stream_name("_Columns", true)?;
    let prop_stream_name = encode_msi_stream_name("Property", true)?;
    let bin_stream_name = encode_msi_stream_name("Binary", true)?;
    let pool_stream_name = encode_msi_stream_name("_StringPool", true)?;
    let data_stream_name = encode_msi_stream_name("_StringData", true)?;

    // _Tables: [Property, "", Binary]
    let mut tbl_bytes = Vec::new();
    for id in [p_prop, 0_u16, p_bin] {
        tbl_bytes.extend_from_slice(&id.to_le_bytes());
    }
    // _Columns: column-major 4 rows (Property.Property, Property.Value, Binary.Name, Binary.Data) with NO 0x2000 PK bit
    let mut col_bytes = Vec::new();
    for tbl_id in [p_prop, p_prop, p_bin, p_bin] {
        col_bytes.extend_from_slice(&tbl_id.to_le_bytes());
    }
    for num in [1_u16, 2_u16, 1_u16, 2_u16] {
        col_bytes.extend_from_slice(&(num ^ 0x8000).to_le_bytes());
    }
    for nm_id in [p_prop, p_val, p_name, p_data] {
        col_bytes.extend_from_slice(&nm_id.to_le_bytes());
    }
    for ty in [0x0D48_u16, 0x1D00_u16, 0x0D48_u16, 0x1900_u16] {
        col_bytes.extend_from_slice(&(ty ^ 0x8000).to_le_bytes());
    }

    let mut w_ok = CfbWriter::new(CfbVersion::V3);
    w_ok.add_stream(&pool_stream_name, &pool_bytes)?;
    w_ok.add_stream(&data_stream_name, &data_bytes)?;
    w_ok.add_stream(&tables_stream_name, &tbl_bytes)?;
    w_ok.add_stream(&cols_stream_name, &col_bytes)?;
    // Binary row with empty PK (pool id 0) + null stream (0)
    w_ok.add_stream(&bin_stream_name, &[0, 0, 0, 0])?;
    let fallback_pkg = Package::from_bytes(&w_ok.build())?;
    crate::check_eq!(
        fallback_pkg
            .database()
            .catalog
            .get_table("Property")
            .map(TableSchema::primary_keys),
        Some(vec!["Property"])
    );

    // Corrupt Property stream length (3 bytes is not a multiple of 4-byte record size)
    let mut w_bad = CfbWriter::new(CfbVersion::V3);
    w_bad.add_stream(&pool_stream_name, &pool_bytes)?;
    w_bad.add_stream(&data_stream_name, &data_bytes)?;
    w_bad.add_stream(&tables_stream_name, &tbl_bytes)?;
    w_bad.add_stream(&cols_stream_name, &col_bytes)?;
    w_bad.add_stream(&prop_stream_name, &[1, 2, 3])?;
    crate::check!(Package::from_bytes(&w_bad.build()).is_err());

    Ok(())
}
