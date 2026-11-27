//! Focused unit test suites per transaction phase (`immediate`, `deferred`, `rollback`, `chainer`, `standard_actions`, `com_odbc_wim`).

mod chainer_orchestration;
mod com_odbc_and_wim;
mod deferred_phase;
mod immediate_phase;
mod rollback_and_commit;
mod standard_actions_matrix;

use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use crate::wix::linker::LinkedDatabase;

/// Creates a standard baseline test database populated with sequence, directory, file, registry, and shortcut rows.
///
/// # Returns
///
/// Populated [`LinkedDatabase`] fixture.
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] if in-memory database initialization fails.
pub(super) fn create_test_database() -> Result<LinkedDatabase> {
    let mut db = LinkedDatabase::new()?;

    for (act, cond, seq) in [
        ("CostInitialize", None, 800),
        ("FileCost", None, 900),
        ("CostFinalize", None, 1000),
        ("CreateFolders", None, 1100),
        ("InstallFiles", None, 1200),
        ("WriteRegistryValues", None, 1300),
        ("CreateShortcuts", None, 1400),
        ("MyCustomAction", Some(r#"INSTALL_MODE = "FULL""#), 1500),
    ] {
        db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String(act.to_string()),
                cond.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                FieldValue::Short(seq),
            ]),
        );
    }

    db.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("AppDir".to_string()),
            FieldValue::Null,
            FieldValue::String("App".to_string()),
        ]),
    );
    db.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("File1".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("app.exe".to_string()),
            FieldValue::Long(2048),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(1),
        ]),
    );
    db.add_record(
        "Registry",
        Record::with_fields(vec![
            FieldValue::String("Reg1".to_string()),
            FieldValue::Short(2),
            FieldValue::String(r"Software\MyApp".to_string()),
            FieldValue::String("Version".to_string()),
            FieldValue::String("1.0.0".to_string()),
        ]),
    );
    db.add_record(
        "Shortcut",
        Record::with_fields(vec![
            FieldValue::String("Sc1".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("AppLnk".to_string()),
        ]),
    );

    Ok(db)
}
