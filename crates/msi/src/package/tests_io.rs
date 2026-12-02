//! Unit tests for [`Package::to_bytes`], [`Package::from_bytes`], [`Package::save`], and [`Package::open`].

use crate::cfb::{
    encode_msi_stream_name, CfbReader, CfbStorage, CfbVersion, CfbWriter,
    SUMMARY_INFORMATION_STREAM,
};
use crate::database::catalogs::{TableSchema, COLUMN_CATALOG_NAME, TABLE_CATALOG_NAME};
use crate::database::string_pool::{StringPool, CODEPAGE_ANSI_1252, CODEPAGE_UTF8};
use crate::database::tables::core::DirectoryRow;
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::types::DirectoryId;
use crate::database::LinkedDatabase;
use crate::error::{MsiError, Result};
use crate::package::{Package, ProductVersion};
use std::collections::HashMap;
use std::path::Path;

/// Corrupts a CFB directory entry's starting sector to point out-of-bounds in the mini-stream.
fn corrupt_stream_entry(bytes: &[u8], stream_name: &str) -> Result<Vec<u8>> {
    let mut corrupted = bytes.to_vec();
    let utf16: Vec<u8> = stream_name
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut offset = 512_usize;
    while offset.saturating_add(128) <= corrupted.len() {
        if corrupted
            .get(offset..offset.saturating_add(utf16.len()))
            .unwrap_or_default()
            == utf16.as_slice()
        {
            crate::error::slice_copy(
                corrupted.as_mut(),
                offset.saturating_add(116)..offset.saturating_add(120),
                &999_999u32.to_le_bytes(),
            );
            crate::error::slice_copy(
                corrupted.as_mut(),
                offset.saturating_add(120)..offset.saturating_add(128),
                &64u64.to_le_bytes(),
            );
            return Ok(corrupted);
        }
        offset = offset.saturating_add(128);
    }
    Err(MsiError::StreamNotFound {
        name: stream_name.to_string(),
    })
}

/// Verifies binary `to_bytes` / `from_bytes` and disk `save` / `open` round-trips.
#[test]
fn test_package_binary_and_disk_roundtrip() -> Result<()> {
    let target_dir = DirectoryId::new("TARGETDIR")?;
    let pkg = Package::builder()
        .product_name("Roundtrip Product")
        .manufacturer("Roundtrip Vendor")
        .version(ProductVersion::new(2, 4, 100))
        .product_code("{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}")
        .add_property("INSTALLLEVEL", "3")
        .add_directory(DirectoryRow {
            directory: target_dir,
            directory_parent: None,
            default_dir: "SourceDir".to_string(),
        })
        .add_embedded_cabinet("#test.cab", vec![0x4D, 0x53, 0x43, 0x46, 0x00, 0x00])
        .build()?;

    let bytes = pkg.to_bytes()?;
    let restored = Package::from_bytes(&bytes)?;

    crate::check_eq!(restored.metadata().product_name(), "Roundtrip Product");
    crate::check_eq!(restored.metadata().manufacturer(), "Roundtrip Vendor");
    crate::check_eq!(
        restored.metadata().version(),
        ProductVersion::new(2, 4, 100)
    );
    crate::check_eq!(
        restored.metadata().product_code(),
        "{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}"
    );
    crate::check_ne!(restored.database().get_records("Property").len(), 0);
    crate::check_eq!(
        restored.get_embedded_cabinet("#test.cab"),
        Some(&[0x4D, 0x53, 0x43, 0x46, 0x00, 0x00][..])
    );

    crate::check!(Package::from_bytes(b"bad").is_err());

    let temp_dir = tempfile::tempdir()?;
    let file_path = temp_dir.path().join("test_save_open.msi");
    pkg.save(&file_path)?;
    let from_file = Package::open(&file_path)?;
    crate::check_eq!(from_file.metadata().product_name(), "Roundtrip Product");

    crate::check!(Package::open(Path::new("/non/existent/msi/package.msi")).is_err());
    crate::check!(pkg.save(temp_dir.path()).is_err());
    Ok(())
}

/// Verifies valid nested CFB `ObjectType::Storage` extraction and corrupted storage error propagation.
#[test]
fn test_package_sub_storage_extraction_and_corruption() -> Result<()> {
    let mut writer_ok = CfbWriter::new(CfbVersion::V3);
    let child = CfbStorage::new("NestedMsm");
    writer_ok.add_storage(child)?;
    let ok_bytes = writer_ok.build();
    let loaded_ok = Package::from_bytes(&ok_bytes)?;
    crate::check!(loaded_ok
        .database()
        .embedded_storages
        .contains_key("NestedMsm"));

    // Stream name consisting solely of MSI_TABLE_STREAM_PREFIX ("\u{4840}") decodes to ("", true)
    let mut writer_fallback = CfbWriter::new(CfbVersion::V3);
    let bare_table_prefix = "\u{4840}";
    writer_fallback.add_stream(bare_table_prefix, &[1, 2, 3])?;
    let pkg_fallback = Package::from_bytes(&writer_fallback.build())?;
    crate::check!(pkg_fallback.database().tables.is_empty());

    // Corrupt a regular stream entry into ObjectType::Storage with invalid child pointer
    let mut writer_bad = CfbWriter::new(CfbVersion::V3);
    writer_bad.add_stream("SubStorage", b"dummy")?;
    let mut bad_bytes = writer_bad.build();
    let root_dir_sec = crate::error::read_u32_le(&bad_bytes, 48) as usize;
    let offset = (root_dir_sec + 1) * 512;
    for i in 1..4 {
        let entry_off = offset + i * 128;
        if bad_bytes.get(entry_off + 66).copied().unwrap_or_default() == 2 {
            crate::error::slice_set(bad_bytes.as_mut(), entry_off + 66, 1);
            crate::error::slice_copy(
                bad_bytes.as_mut(),
                entry_off + 76..entry_off + 80,
                &999u32.to_le_bytes(),
            );
        }
    }
    crate::check!(Package::from_bytes(&bad_bytes).is_err());
    Ok(())
}

/// Verifies `Package::from_bytes` handles corrupted summary streams, unencoded streams, and corrupted FAT chains.
#[test]
fn test_package_from_bytes_edge_cases_and_corrupt_streams() -> Result<()> {
    let mut writer = CfbWriter::new(CfbVersion::V4);
    writer.add_stream(SUMMARY_INFORMATION_STREAM, b"corrupted-summary-data")?;
    let misc_msi_stream = encode_msi_stream_name("MiscCab", false)?;
    writer.add_stream(&misc_msi_stream, b"cab-data-1")?;
    writer.add_stream("RawAsciiStream", b"raw-data-2")?;
    let unknown_tbl_stream = encode_msi_stream_name("NonExistentTbl", true)?;
    writer.add_stream(&unknown_tbl_stream, b"some-table-bytes")?;

    let pkg = Package::from_bytes(&writer.build())?;
    crate::check_eq!(pkg.metadata().product_name(), "Unknown Product");
    crate::check_eq!(pkg.metadata().manufacturer(), "Unknown Manufacturer");
    crate::check_eq!(
        pkg.metadata().product_code(),
        "{00000000-0000-0000-0000-000000000000}"
    );
    crate::check_eq!(pkg.metadata().version(), ProductVersion::new(1, 0, 0));
    crate::check_eq!(
        pkg.get_embedded_cabinet("MiscCab"),
        Some(&b"cab-data-1"[..])
    );
    crate::check_eq!(
        pkg.get_embedded_cabinet("RawAsciiStream"),
        Some(&b"raw-data-2"[..])
    );

    // Corrupted _StringPool deserialization failure
    let mut bad_pool_writer = CfbWriter::new(CfbVersion::V4);
    bad_pool_writer.add_stream(&encode_msi_stream_name("_StringPool", true)?, b"short")?;
    bad_pool_writer.add_stream(&encode_msi_stream_name("_StringData", true)?, b"data")?;
    crate::check!(Package::from_bytes(&bad_pool_writer.build()).is_err());

    // Corrupt individual streams in a valid serialized MSI
    let mut valid_pkg = Package::builder()
        .product_name("Corruptible Product")
        .manufacturer("Corruptible Vendor")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{12345678-1234-1234-1234-123456789012}")
        .add_embedded_cabinet("#cab1.cab", vec![1, 2, 3])
        .build()?;
    valid_pkg
        .database_mut()
        .embedded_storages
        .insert("ColonStorage".to_string(), b"storage-bytes".to_vec());
    let valid_bytes = valid_pkg.to_bytes()?;

    let pool_stream = encode_msi_stream_name("_StringPool", true)?;
    let data_stream = encode_msi_stream_name("_StringData", true)?;
    let cols_stream = encode_msi_stream_name(COLUMN_CATALOG_NAME, true)?;
    let prop_stream = encode_msi_stream_name("Property", true)?;
    let cab1_stream = encode_msi_stream_name("cab1.cab", false)?;
    let storage_stream = format!(":{}", encode_msi_stream_name("ColonStorage", false)?);

    for name in [
        &pool_stream,
        &data_stream,
        &cab1_stream,
        &cols_stream,
        &prop_stream,
        &storage_stream,
    ] {
        let corrupted = corrupt_stream_entry(&valid_bytes, name)?;
        crate::check!(Package::from_bytes(&corrupted).is_err());
    }
    crate::check!(matches!(
        corrupt_stream_entry(&valid_bytes, "NonExistentStream"),
        Err(MsiError::StreamNotFound { .. })
    ));
    Ok(())
}

/// Verifies `Package::to_bytes` catalog synthesis, invalid table names, and embedded storage round-trips.
#[test]
fn test_package_to_bytes_edge_cases_and_storages() -> Result<()> {
    let mut pkg = Package::builder()
        .product_name("Edge Product")
        .manufacturer("Edge Corp")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{11111111-1111-1111-1111-111111111111}")
        .build()?;

    pkg.database_mut().tables.insert(
        TABLE_CATALOG_NAME.to_string(),
        vec![Record::with_fields(vec![FieldValue::String(
            "Property".to_string(),
        )])],
    );
    pkg.database_mut().tables.insert(
        COLUMN_CATALOG_NAME.to_string(),
        vec![Record::with_fields(vec![
            FieldValue::String("Property".to_string()),
            FieldValue::Short(1),
            FieldValue::String("Property".to_string()),
            FieldValue::Short(0x0400),
        ])],
    );
    pkg.database_mut().tables.insert(
        "NoSchemaTable".to_string(),
        vec![Record::with_fields(vec![FieldValue::String(
            "Test".to_string(),
        )])],
    );
    crate::check_ne!(pkg.to_bytes()?.len(), 0);

    // Empty _Tables and _Columns explicitly present
    let mut pkg_empty_cats = Package::from_database(LinkedDatabase::default(), HashMap::new());
    pkg_empty_cats
        .database_mut()
        .tables
        .insert(TABLE_CATALOG_NAME.to_string(), Vec::new());
    pkg_empty_cats
        .database_mut()
        .tables
        .insert(COLUMN_CATALOG_NAME.to_string(), Vec::new());
    crate::check_ne!(pkg_empty_cats.to_bytes()?.len(), 0);

    // Invalid table name failing encode_msi_stream_name
    let mut pkg_invalid_tbl = Package::default();
    pkg_invalid_tbl
        .database_mut()
        .catalog
        .add_table(TableSchema::new("Invalid Table Name With Spaces!"))?;
    pkg_invalid_tbl.database_mut().tables.insert(
        "Invalid Table Name With Spaces!".to_string(),
        vec![Record::with_fields(vec![FieldValue::String(
            "Test".to_string(),
        )])],
    );
    crate::check!(pkg_invalid_tbl.to_bytes().is_err());

    // Duplicate cabinet colliding with SummaryInformation stream
    let mut pkg_dup_cab = Package::default();
    pkg_dup_cab
        .embedded_cabinets_mut()
        .insert(SUMMARY_INFORMATION_STREAM.to_string(), vec![1, 2, 3]);
    crate::check!(pkg_dup_cab.to_bytes().is_err());

    // Long cabinet & storage names triggering fallback in encode_msi_stream_name(..., false) + roundtrip
    let mut pkg_st = Package::from_database(LinkedDatabase::default(), HashMap::new());
    pkg_st
        .database_mut()
        .embedded_storages
        .insert("ChildMsm".to_string(), b"MSM_PAYLOAD".to_vec());
    pkg_st
        .database_mut()
        .embedded_storages
        .insert("custom-storage".to_string(), b"DASH_PAYLOAD".to_vec());
    let st_bytes = pkg_st.to_bytes()?;
    let pkg_st_loaded = Package::from_bytes(&st_bytes)?;
    crate::check_eq!(
        pkg_st_loaded
            .database()
            .embedded_storages
            .get("ChildMsm")
            .map(Vec::as_slice),
        Some(b"MSM_PAYLOAD".as_slice())
    );
    crate::check_eq!(
        pkg_st_loaded
            .database()
            .embedded_storages
            .get("custom-storage")
            .map(Vec::as_slice),
        Some(b"DASH_PAYLOAD".as_slice())
    );
    Ok(())
}

/// Verifies MS-CFB stream name parity and corrupted summary info fallback with valid string pool.
#[test]
fn test_package_table_stream_name_parity() -> Result<()> {
    let pkg = Package::builder()
        .product_name("Test App")
        .manufacturer("Vendor")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{12345678-1234-1234-1234-123456789012}")
        .add_embedded_cabinet("#payload.cab", vec![0xCA, 0xFE])
        .build()?;

    let bytes = pkg.to_bytes()?;
    let reader = CfbReader::new(&bytes)?;
    let all_stream_names: Vec<String> = reader
        .entries()
        .iter()
        .filter(|e| !e.name().is_empty())
        .map(|e| e.name().to_string())
        .collect();

    for expected in [
        encode_msi_stream_name("_StringPool", true)?,
        encode_msi_stream_name("_StringData", true)?,
        encode_msi_stream_name("_Tables", true)?,
        encode_msi_stream_name("_Columns", true)?,
        encode_msi_stream_name("Property", true)?,
        encode_msi_stream_name("payload.cab", false)?,
        SUMMARY_INFORMATION_STREAM.to_string(),
    ] {
        crate::check!(all_stream_names.contains(&expected));
    }

    // Corrupted SummaryInformation stream with valid _StringPool / _StringData
    let mut writer = CfbWriter::new(CfbVersion::V4);
    let pool = StringPool::new(CODEPAGE_ANSI_1252);
    let (pool_bytes, data_bytes) = pool.serialize();
    writer.add_stream(&encode_msi_stream_name("_StringPool", true)?, &pool_bytes)?;
    writer.add_stream(&encode_msi_stream_name("_StringData", true)?, &data_bytes)?;
    writer.add_stream(SUMMARY_INFORMATION_STREAM, b"NOT_A_VALID_SUMMARY_INFO")?;
    let fallback_pkg = Package::from_bytes(&writer.build())?;
    crate::check_eq!(fallback_pkg.metadata().product_name(), "Unknown Product");

    // Unaligned table bytes with or without _Columns stream return explicit CfbCorrupted
    let mut w_unaligned = CfbWriter::new(CfbVersion::V4);
    let mut utf8_pool = vec![0u8; 4];
    crate::error::slice_copy(utf8_pool.as_mut(), 0..2, &CODEPAGE_UTF8.to_le_bytes());
    let col_cat_stream = encode_msi_stream_name(COLUMN_CATALOG_NAME, true)?;
    w_unaligned.add_stream(&encode_msi_stream_name("_StringPool", true)?, &utf8_pool)?;
    w_unaligned.add_stream(&encode_msi_stream_name("_StringData", true)?, &[])?;
    w_unaligned.add_stream(&encode_msi_stream_name("_Tables", true)?, &[1, 2, 3])?;
    w_unaligned.add_stream(&col_cat_stream, &[1, 2, 3])?;
    crate::check!(Package::from_bytes(&w_unaligned.build()).is_err());

    let mut w_unaligned_tbl = CfbWriter::new(CfbVersion::V4);
    w_unaligned_tbl.add_stream(&encode_msi_stream_name("_StringPool", true)?, &utf8_pool)?;
    w_unaligned_tbl.add_stream(&encode_msi_stream_name("_StringData", true)?, &[])?;
    w_unaligned_tbl.add_stream(&encode_msi_stream_name("_Tables", true)?, &[1, 2, 3])?;
    crate::check!(Package::from_bytes(&w_unaligned_tbl.build()).is_err());

    // Empty 0-row tables (ListBox, Signature) round-trip via _Tables + _Columns without !<Table> stream
    let mut empty_tbl_pkg = Package::default();
    empty_tbl_pkg
        .database_mut()
        .tables
        .insert("ListBox".to_string(), Vec::new());
    empty_tbl_pkg
        .database_mut()
        .tables
        .insert("Signature".to_string(), Vec::new());
    empty_tbl_pkg
        .database_mut()
        .tables
        .insert("UnregisteredEmpty".to_string(), Vec::new());
    empty_tbl_pkg
        .database_mut()
        .tables
        .insert("_InternalEmpty".to_string(), Vec::new());
    let rt_empty = Package::from_bytes(&empty_tbl_pkg.to_bytes()?)?;
    crate::check!(rt_empty.database().tables.contains_key("ListBox"));
    crate::check_eq!(rt_empty.database().get_records("ListBox").len(), 0);
    crate::check!(rt_empty.database().tables.contains_key("Signature"));
    crate::check!(!rt_empty.database().tables.contains_key("UnregisteredEmpty"));
    Ok(())
}
