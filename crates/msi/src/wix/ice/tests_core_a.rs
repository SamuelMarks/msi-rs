//! Unit tests for core ICE rules `ICE01` through `ICE09` across `structural`, `components`, and `files`.

use crate::database::catalogs::DatabaseCatalog;
use crate::database::tables::record::{FieldValue, Record};
use crate::wix::ice::{components, files, structural};
use crate::wix::linker::LinkedDatabase;

/// Verifies `ICE01`, `ICE02`, and `ICE03` structural and feature-cycle checks.
#[test]
fn test_ice01_ice02_and_ice03() {
    let mut missing_cat_db = LinkedDatabase {
        catalog: DatabaseCatalog::new(),
        ..LinkedDatabase::default()
    };
    assert!(structural::validate_ice01(&missing_cat_db).is_some());
    missing_cat_db = LinkedDatabase::default();
    assert!(structural::validate_ice01(&missing_cat_db).is_none());

    let mut db = LinkedDatabase::default();
    for (feat, parent) in [
        ("F1", Some("F2")),
        ("F2", Some("F1")),
        ("Root", Some("")),
        ("NullParent", None),
    ] {
        db.add_record(
            "Feature",
            Record::with_fields(vec![
                FieldValue::String(feat.to_string()),
                parent.map_or(FieldValue::Null, |p| FieldValue::String(p.to_string())),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(1),
                FieldValue::Null,
                FieldValue::Short(0),
            ]),
        );
    }
    db.add_record(
        "Feature",
        Record::with_fields(vec![FieldValue::Short(1), FieldValue::Null]),
    );
    assert!(components::validate_ice02(&db).is_some());

    let mut acyclic_db = LinkedDatabase::default();
    acyclic_db.add_record(
        "Feature",
        Record::with_fields(vec![
            FieldValue::String("Child".to_string()),
            FieldValue::String("Parent".to_string()),
        ]),
    );
    assert!(components::validate_ice02(&acyclic_db).is_none());

    let mut db_ice3 = LinkedDatabase::default();
    db_ice3.tables.insert(
        "Property".to_string(),
        vec![Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::Null,
        ])],
    );
    assert!(structural::validate_ice03(&db_ice3).is_some());

    let mut db_ice3_dup = LinkedDatabase::default();
    db_ice3_dup.tables.insert(
        "Directory".to_string(),
        vec![
            Record::with_fields(vec![
                FieldValue::String("TARGETDIR".to_string()),
                FieldValue::Null,
                FieldValue::String("SourceDir".to_string()),
            ]),
            Record::with_fields(vec![
                FieldValue::String("TARGETDIR".to_string()),
                FieldValue::Null,
                FieldValue::String("SourceDir".to_string()),
            ]),
        ],
    );
    assert!(structural::validate_ice03(&db_ice3_dup).is_some());

    let mut db_ice3_keyless = LinkedDatabase::default();
    db_ice3_keyless.catalog.upsert_table(
        crate::database::TableSchema::new("KeylessTbl").with_column(
            crate::database::column::ColumnDef::new(
                "Note",
                crate::database::column::DataType::String { max_len: 64 },
            )
            .nullable(),
        ),
    );
    db_ice3_keyless.tables.insert(
        "KeylessTbl".to_string(),
        vec![Record::with_fields(vec![FieldValue::String(
            "ok".to_string(),
        )])],
    );
    assert!(structural::validate_ice03(&db_ice3_keyless).is_none());

    let mut db_ice3_unknown = LinkedDatabase::default();
    db_ice3_unknown.tables.insert(
        "UnregisteredCustomTable".to_string(),
        vec![Record::with_fields(vec![FieldValue::Null])],
    );
    assert!(structural::validate_ice03(&db_ice3_unknown).is_none());
}

/// Verifies `ICE04` and `ICE05` `File` and `Media` sequence checks.
#[test]
fn test_ice04_and_ice05_file_and_media_sequences() {
    let mut db_ice4 = LinkedDatabase::default();
    db_ice4.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("File1".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("file1.txt".to_string()),
            FieldValue::Long(100),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(2),
        ]),
    );
    db_ice4.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("FileNullSeq".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("f.txt".to_string()),
            FieldValue::Long(10),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    assert!(files::validate_ice04(&db_ice4).is_some());

    let mut db_ok = LinkedDatabase::default();
    assert!(files::validate_ice05(&db_ok).is_none());
    db_ok.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("F1".to_string()),
            FieldValue::String("C1".to_string()),
            FieldValue::String("a.txt".to_string()),
            FieldValue::Long(10),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(1),
        ]),
    );
    assert!(files::validate_ice04(&db_ok).is_none());
    assert!(files::validate_ice05(&db_ok).is_some());

    db_ok.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("F2".to_string()),
            FieldValue::String("C1".to_string()),
            FieldValue::String("b.txt".to_string()),
            FieldValue::Long(10),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(2),
        ]),
    );
    db_ok.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Short(1), FieldValue::Long(1)]),
    );
    db_ok.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Short(4), FieldValue::Long(0)]),
    );
    db_ok.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Short(2), FieldValue::Null]),
    );
    assert!(files::validate_ice05(&db_ok).is_some());

    db_ok.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Short(3), FieldValue::Long(2)]),
    );
    assert!(files::validate_ice05(&db_ok).is_none());

    // Exercise CustomAction Type 35 directory setter in ICE37
    let mut db37 = LinkedDatabase::default();
    db37.add_record(
        "CustomAction",
        Record::with_fields(vec![
            FieldValue::String("SetDir35".to_string()),
            FieldValue::Short(35),
            FieldValue::String("INSTALLDIR".to_string()),
        ]),
    );
    assert!(structural::validate_ice37(&db37).is_none());
}

/// Verifies `ICE06`, `ICE07`, `ICE08`, and `ICE09` file size, font, GUID, and keypath checks.
#[test]
fn test_ice06_to_ice09_comprehensive() {
    let mut db_ice6 = LinkedDatabase::default();
    for (id, name, sz, ver) in [
        ("FVers", "f1.dll", Some(-1), Some("1.0.0.0")),
        ("FEmptyVer", "f2.txt", Some(100), Some("")),
        ("FNullSz", "f3.ttf", None, None),
        ("FOtf", "f4.OTF", Some(10), Some("1.0")),
    ] {
        db_ice6.add_record(
            "File",
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                FieldValue::String("Comp1".to_string()),
                FieldValue::String(name.to_string()),
                sz.map_or(FieldValue::Null, FieldValue::Long),
                ver.map_or(FieldValue::Null, |v| FieldValue::String(v.to_string())),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(1),
            ]),
        );
    }
    db_ice6.add_record("File", Record::with_fields(vec![FieldValue::Null]));
    assert!(files::validate_ice06(&db_ice6).is_none());
    assert!(files::validate_ice07(&db_ice6).is_none());

    db_ice6.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("FBadSz".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("bad.txt".to_string()),
            FieldValue::Long(-5),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(2),
        ]),
    );
    assert!(files::validate_ice06(&db_ice6).is_some());

    let mut db_ice8 = LinkedDatabase::default();
    for (comp, guid) in [
        ("C1", Some("{11111111-1111-1111-1111-111111111111}")),
        ("C1", Some("{11111111-1111-1111-1111-111111111111}")),
        ("CEmpty", Some("")),
        ("CNull", None),
    ] {
        db_ice8.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String(comp.to_string()),
                guid.map_or(FieldValue::Null, |g| FieldValue::String(g.to_string())),
            ]),
        );
    }
    assert!(components::validate_ice08(&db_ice8).is_none());
    db_ice8.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("C2".to_string()),
            FieldValue::String("{11111111-1111-1111-1111-111111111111}".to_string()),
        ]),
    );
    assert!(components::validate_ice08(&db_ice8).is_some());
}

/// Verifies `ICE09` component file, directory, and registry keypath validation.
#[test]
fn test_ice09_component_keypaths() {
    let mut db_ice9 = LinkedDatabase::default();
    db_ice9.add_record(
        "File",
        Record::with_fields(vec![FieldValue::String("ValidFile".to_string())]),
    );
    db_ice9.add_record("File", Record::with_fields(vec![FieldValue::Null]));
    db_ice9.add_record(
        "Registry",
        Record::with_fields(vec![FieldValue::String("ValidReg".to_string())]),
    );
    db_ice9.add_record("Registry", Record::with_fields(vec![FieldValue::Null]));
    db_ice9.add_record(
        "Directory",
        Record::with_fields(vec![FieldValue::String("ValidDir".to_string())]),
    );
    db_ice9.add_record("Directory", Record::with_fields(vec![FieldValue::Null]));
    for (comp, attr, kp) in [
        ("CF", Some(0), Some("ValidFile")),
        ("CD", None, Some("ValidDir")),
        ("CR", Some(0x0004), Some("ValidReg")),
        ("CE", Some(0), Some("")),
        ("CN", Some(0), None),
    ] {
        db_ice9.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String(comp.to_string()),
                FieldValue::Null,
                FieldValue::String("ValidDir".to_string()),
                attr.map_or(FieldValue::Null, FieldValue::Short),
                FieldValue::Null,
                kp.map_or(FieldValue::Null, |k| FieldValue::String(k.to_string())),
            ]),
        );
    }
    assert!(components::validate_ice09(&db_ice9).is_none());

    let mut db_ice9_bad_reg = db_ice9.clone();
    db_ice9_bad_reg.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("CBadReg".to_string()),
            FieldValue::Null,
            FieldValue::String("ValidDir".to_string()),
            FieldValue::Short(0x0004),
            FieldValue::Null,
            FieldValue::String("MissingReg".to_string()),
        ]),
    );
    assert!(components::validate_ice09(&db_ice9_bad_reg).is_some());

    db_ice9.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("CBadFile".to_string()),
            FieldValue::Null,
            FieldValue::String("ValidDir".to_string()),
            FieldValue::Short(0),
            FieldValue::Null,
            FieldValue::String("MissingFile".to_string()),
        ]),
    );
    assert!(components::validate_ice09(&db_ice9).is_some());
}
