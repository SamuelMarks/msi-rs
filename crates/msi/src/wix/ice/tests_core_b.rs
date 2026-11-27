//! Unit tests for core ICE rules `ICE18`, `ICE20`, `ICE30`, `ICE33`, and `ICE38`.

use crate::database::tables::record::{FieldValue, Record};
use crate::wix::ice::{components, files, sequences, system};
use crate::wix::linker::LinkedDatabase;

/// Verifies `ICE18` keypath ownership and `ICE20` standard sequence ordering.
#[test]
fn test_ice18_and_ice20() {
    let mut db18 = LinkedDatabase::default();
    db18.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("F1".to_string()),
            FieldValue::String("CompOwner".to_string()),
        ]),
    );
    db18.add_record("File", Record::with_fields(vec![FieldValue::Null]));
    for (comp, kp) in [
        ("CompOwner", Some("F1")),
        ("CompEmpty", Some("")),
        ("CompUnk", Some("OtherKey")),
        ("CompNull", None),
    ] {
        db18.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String(comp.to_string()),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Null,
                kp.map_or(FieldValue::Null, |k| FieldValue::String(k.to_string())),
            ]),
        );
    }
    assert!(components::validate_ice18(&db18).is_none());

    db18.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("WrongComp".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(0),
            FieldValue::Null,
            FieldValue::String("F1".to_string()),
        ]),
    );
    assert!(components::validate_ice18(&db18).is_some());

    let mut db20_ok = LinkedDatabase::default();
    for (act, seq) in [
        ("CostInitialize", Some(800)),
        ("CostFinalize", Some(1000)),
        ("InstallInitialize", Some(1500)),
        ("InstallFinalize", Some(6600)),
        ("NullSeqAct", None),
    ] {
        db20_ok.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String(act.to_string()),
                FieldValue::Null,
                seq.map_or(FieldValue::Null, FieldValue::Short),
            ]),
        );
    }
    assert!(sequences::validate_ice20(&db20_ok).is_none());

    let mut db20_bad_inst = LinkedDatabase::default();
    db20_bad_inst.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("InstallInitialize".to_string()),
            FieldValue::Null,
            FieldValue::Short(7000),
        ]),
    );
    db20_bad_inst.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("InstallFinalize".to_string()),
            FieldValue::Null,
            FieldValue::Short(6600),
        ]),
    );
    assert!(sequences::validate_ice20(&db20_bad_inst).is_some());

    let mut db20_bad_cost = LinkedDatabase::default();
    db20_bad_cost.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("CostInitialize".to_string()),
            FieldValue::Null,
            FieldValue::Short(1200),
        ]),
    );
    db20_bad_cost.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("CostFinalize".to_string()),
            FieldValue::Null,
            FieldValue::Short(1000),
        ]),
    );
    assert!(sequences::validate_ice20(&db20_bad_cost).is_some());
}

/// Verifies `ICE30` cross-component filename collision detection in shared directories.
#[test]
fn test_ice30_filename_collisions() {
    let mut db30 = LinkedDatabase::default();
    db30.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("CompA".to_string()),
            FieldValue::Null,
            FieldValue::String("DirA".to_string()),
        ]),
    );
    db30.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("CompB".to_string()),
            FieldValue::Null,
            FieldValue::String("DirA".to_string()),
        ]),
    );
    db30.add_record("Component", Record::with_fields(vec![FieldValue::Null]));
    db30.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("FNonStr".to_string()),
            FieldValue::String("CompA".to_string()),
            FieldValue::Short(42),
        ]),
    );
    db30.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("FUnkComp".to_string()),
            FieldValue::String("MissingComp".to_string()),
            FieldValue::String("x.txt".to_string()),
        ]),
    );
    db30.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("F1".to_string()),
            FieldValue::String("CompA".to_string()),
            FieldValue::String("SHORT~1.TXT|Readme.txt".to_string()),
        ]),
    );
    db30.tables
        .entry("File".to_string())
        .or_default()
        .push(Record::with_fields(vec![
            FieldValue::String("F1".to_string()),
            FieldValue::String("CompA".to_string()),
            FieldValue::String("readme.txt".to_string()),
        ]));
    db30.add_record("File", Record::with_fields(vec![FieldValue::Null]));
    assert!(files::validate_ice30(&db30).is_none());

    db30.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("F2".to_string()),
            FieldValue::String("CompB".to_string()),
            FieldValue::String("README.TXT".to_string()),
        ]),
    );
    assert!(files::validate_ice30(&db30).is_some());
}

/// Verifies `ICE33` invalid `Class` CLSID error and `Registry` COM CLSID warnings.
#[test]
fn test_ice33_com_registration() {
    for bad_clsid in ["bad-clsid", "{no-closing-brace", "{short}"] {
        let mut db33_bad_cls = LinkedDatabase::default();
        db33_bad_cls.add_record(
            "Class",
            Record::with_fields(vec![FieldValue::String(bad_clsid.to_string())]),
        );
        assert!(system::validate_ice33(&db33_bad_cls).is_some());
    }

    for (root, key) in [
        (0i16, r"CLSID\{11111111-1111-1111-1111-111111111111}"),
        (0i16, r"App\InprocServer32"),
        (
            2i16,
            r"Software\Classes\CLSID\{11111111-1111-1111-1111-111111111111}",
        ),
    ] {
        let mut db33_warn = LinkedDatabase::default();
        db33_warn.add_record(
            "Class",
            Record::with_fields(vec![FieldValue::String(
                "{11111111-1111-1111-1111-111111111111}".to_string(),
            )]),
        );
        db33_warn.add_record("Class", Record::with_fields(vec![FieldValue::Null]));
        db33_warn.add_record(
            "Registry",
            Record::with_fields(vec![
                FieldValue::String("R1".to_string()),
                FieldValue::Short(root),
                FieldValue::String(key.to_string()),
            ]),
        );
        let rep = system::validate_ice33(&db33_warn);
        assert!(rep.is_some_and(|r| !r.is_error));
    }

    let mut db33_ok = LinkedDatabase::default();
    for (id, root, key) in [
        ("R0", 0i16, r"SafeHkcr\Key"),
        ("R1", 1i16, r"Software\User"),
        ("R2", 2i16, r"Software\Contoso"),
    ] {
        db33_ok.add_record(
            "Registry",
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                FieldValue::Short(root),
                FieldValue::String(key.to_string()),
            ]),
        );
    }
    db33_ok.add_record("Registry", Record::with_fields(vec![FieldValue::Null]));
    assert!(system::validate_ice33(&db33_ok).is_none());
}

/// Verifies `ICE38` user-profile component `HKCU` registry keypath validation.
#[test]
fn test_ice38_user_profile_keypaths() {
    let mut db38 = LinkedDatabase::default();
    db38.add_record(
        "Registry",
        Record::with_fields(vec![
            FieldValue::String("RegHkcu".to_string()),
            FieldValue::Short(1),
        ]),
    );
    db38.add_record(
        "Registry",
        Record::with_fields(vec![
            FieldValue::String("RegHklm".to_string()),
            FieldValue::Short(2),
        ]),
    );
    db38.add_record("Registry", Record::with_fields(vec![FieldValue::Null]));
    for (comp, dir, attr, kp) in [
        (
            "COk",
            Some("LocalAppDataFolder"),
            Some(0x0010),
            Some("RegHkcu"),
        ),
        ("CNoRegFlag", Some("AppDataFolder"), None, Some("RegHklm")),
        ("CNullKp", Some("AppDataFolder"), Some(0x0010), None),
        (
            "CMissingReg",
            Some("AppDataFolder"),
            Some(0x0010),
            Some("UnkReg"),
        ),
        (
            "COtherDir",
            Some("TARGETDIR"),
            Some(0x0010),
            Some("RegHklm"),
        ),
        ("CNullDir", None, Some(0x0010), Some("RegHklm")),
    ] {
        db38.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String(comp.to_string()),
                FieldValue::Null,
                dir.map_or(FieldValue::Null, |d| FieldValue::String(d.to_string())),
                attr.map_or(FieldValue::Null, FieldValue::Short),
                FieldValue::Null,
                kp.map_or(FieldValue::Null, |k| FieldValue::String(k.to_string())),
            ]),
        );
    }
    assert!(components::validate_ice38(&db38).is_none());

    db38.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("CBad".to_string()),
            FieldValue::Null,
            FieldValue::String("AppDataFolder".to_string()),
            FieldValue::Short(0x0010),
            FieldValue::Null,
            FieldValue::String("RegHklm".to_string()),
        ]),
    );
    assert!(components::validate_ice38(&db38).is_some());
}
