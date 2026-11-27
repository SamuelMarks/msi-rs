//! Modular unit tests for the `msi-cli` command-line dispatcher.
#![allow(
    clippy::option_if_let_else,
    reason = "Explicit match/if-let control flow is clearer than nested map_or_else closures"
)]
#![allow(
    clippy::shadow_unrelated,
    reason = "Intentional clippy::shadow_unrelated allowance for domain/ABI compatibility"
)]

use super::*;
use msi::wix::LinkedDatabase;

/// Helper to convert string slices to `OsString` vector.
///
/// # Arguments
///
/// * `args` - Command-line or invocation arguments slice.
///
/// # Returns
///
/// Vector of `std::ffi::OsString` items.
fn to_os(args: &[&str]) -> Vec<std::ffi::OsString> {
    args.iter().map(std::ffi::OsString::from).collect()
}

/// Helper creating a test package, testing both builder success and fallback paths.
///
/// # Arguments
///
/// * `valid` - Whether the state or condition is valid.
///
/// # Returns
///
/// Newly constructed in-memory [`Package`] fixture for CLI tests.
fn make_test_pkg(valid: bool) -> Package {
    let name = if valid { "Test App" } else { "" };
    if let Ok(pkg) = Package::builder()
        .product_name(name)
        .manufacturer("Test Vendor")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{12345678-1234-1234-1234-1234567890AB}")
        .build()
    {
        pkg
    } else {
        Package::from_database(LinkedDatabase::new().unwrap_or_default(), HashMap::new())
    }
}

/// Helper creating a real app package for lifecycle tests.
///
/// # Arguments
///
/// * `valid` - Whether the state or condition is valid.
///
/// # Returns
///
/// Newly constructed in-memory [`Package`] fixture for CLI tests.
fn make_real_app_pkg(valid: bool) -> Package {
    let name = if valid { "Real Cli App" } else { "" };
    if let Ok(pkg) = Package::builder()
        .product_name(name)
        .manufacturer("Acme Systems")
        .version(ProductVersion::new(1, 2, 0))
        .product_code("{22222222-3333-4444-5555-666666666666}")
        .add_property("INSTALLLEVEL", "1")
        .add_embedded_cabinet("#cab1.cab", vec![0x4D, 0x53, 0x43, 0x46, 0x00, 0x00])
        .build()
    {
        pkg
    } else {
        Package::from_database(LinkedDatabase::new().unwrap_or_default(), HashMap::new())
    }
}

/// Helper creating a nolog app package, testing both builder success and fallback paths.
///
/// # Arguments
///
/// * `valid` - Whether the state or condition is valid.
///
/// # Returns
///
/// Newly constructed in-memory [`Package`] fixture for CLI tests.
fn make_nolog_pkg(valid: bool) -> Package {
    let name = if valid { "NoLog App" } else { "" };
    if let Ok(pkg) = Package::builder()
        .product_name(name)
        .manufacturer("Acme Systems")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{33333333-3333-4444-5555-666666666666}")
        .build()
    {
        pkg
    } else {
        Package::from_database(LinkedDatabase::new().unwrap_or_default(), HashMap::new())
    }
}

/// Helper creating a decompile package, testing both builder success and fallback paths.
///
/// # Arguments
///
/// * `valid` - Whether the state or condition is valid.
///
/// # Returns
///
/// Newly constructed in-memory [`Package`] fixture for CLI tests.
fn make_decompile_pkg(valid: bool) -> Package {
    let name = if valid { "DecompileTarget" } else { "" };
    let mut cab_writer = msi::cab::CabinetWriter::new(msi::cab::CompressionType::None);
    drop(cab_writer.add_file("embedded.txt", b"cab content"));
    let cab_bytes = cab_writer.build().unwrap_or_default();
    if let Ok(pkg) = Package::builder()
        .product_name(name)
        .manufacturer("Acme")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{33333333-4444-5555-6666-777777777777}")
        .add_embedded_cabinet("#decompile_cab.cab", cab_bytes)
        .build()
    {
        pkg
    } else {
        Package::from_database(LinkedDatabase::new().unwrap_or_default(), HashMap::new())
    }
}

/// Helper constructing an MSI package that fails condition parsing during preparation.
///
/// # Returns
///
/// Newly constructed in-memory [`Package`] fixture for CLI tests.
fn make_bad_condition_pkg() -> Package {
    let mut pkg = make_test_pkg(true);
    let mut schema = msi::database::catalogs::TableSchema::new("InstallExecuteSequence");
    schema.columns.push(msi::database::column::ColumnDef::new(
        "Action",
        msi::database::column::DataType::String { max_len: 72 },
    ));
    schema.columns.push(msi::database::column::ColumnDef::new(
        "Condition",
        msi::database::column::DataType::String { max_len: 255 },
    ));
    schema.columns.push(msi::database::column::ColumnDef::new(
        "Sequence",
        msi::database::column::DataType::Short,
    ));
    drop(pkg.database_mut().catalog.add_table(schema));

    pkg.database_mut().add_record(
        "InstallExecuteSequence",
        msi::database::tables::record::Record::with_fields(vec![
            FieldValue::String("CustomAction1".to_string()),
            FieldValue::String("1 AND".to_string()),
            FieldValue::Short(100),
        ]),
    );
    pkg
}

mod create_info_worker;
mod decompile_pack;
mod functional_args;
mod install_dispatch;
mod lifecycle_harvest;
