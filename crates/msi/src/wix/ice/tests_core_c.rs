//! Unit tests for core ICE rules `ICE61`, `ICE80`, `ICE99`, `ICE101`, `ICE103`, and filtered `IceRegistry` execution.

use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use crate::wix::ice::{advanced, files, structural, ui};
use crate::wix::linker::{LinkedDatabase, Linker};

/// Verifies `ICE61` `Upgrade.VersionMin` and `ICE99` directory parent cycle checks.
#[test]
fn test_ice61_and_ice99() {
    let mut db61 = LinkedDatabase::default();
    assert!(advanced::validate_ice61(&db61).is_none());
    db61.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("Manufacturer".to_string()),
            FieldValue::String("Acme".to_string()),
        ]),
    );
    db61.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("ProductVersion".to_string()),
            FieldValue::String("not_a_version".to_string()),
        ]),
    );
    assert!(advanced::validate_ice61(&db61).is_none());

    let mut db61_ver = LinkedDatabase::default();
    db61_ver.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("ProductVersion".to_string()),
            FieldValue::String("2.0.0".to_string()),
        ]),
    );
    for min_v in [Some("1.5.0"), Some("bad_ver"), None] {
        db61_ver.add_record(
            "Upgrade",
            Record::with_fields(vec![
                FieldValue::String("{11111111-1111-1111-1111-111111111111}".to_string()),
                min_v.map_or(FieldValue::Null, |v| FieldValue::String(v.to_string())),
            ]),
        );
    }
    assert!(advanced::validate_ice61(&db61_ver).is_none());
    db61_ver.add_record(
        "Upgrade",
        Record::with_fields(vec![
            FieldValue::String("{22222222-2222-2222-2222-222222222222}".to_string()),
            FieldValue::String("3.0.0".to_string()),
        ]),
    );
    assert!(advanced::validate_ice61(&db61_ver).is_some());

    // ICE99: self-parent TARGETDIR allowed, 2-node cycle rejected
    let mut db99 = LinkedDatabase::default();
    for (d, p) in [
        ("TARGETDIR", Some("TARGETDIR")),
        ("EmptyP", Some("")),
        ("NullP", None),
        ("Sub", Some("TARGETDIR")),
    ] {
        db99.add_record(
            "Directory",
            Record::with_fields(vec![
                FieldValue::String(d.to_string()),
                p.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            ]),
        );
    }
    db99.add_record("Directory", Record::with_fields(vec![FieldValue::Null]));
    assert!(structural::validate_ice99(&db99).is_none());
    db99.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("D1".to_string()),
            FieldValue::String("D2".to_string()),
        ]),
    );
    db99.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("D2".to_string()),
            FieldValue::String("D1".to_string()),
        ]),
    );
    assert!(structural::validate_ice99(&db99).is_some());
}

/// Verifies `ICE101`, `ICE103`, and filtered `Linker::run_ice_validations_filtered` execution.
#[test]
fn test_ice101_ice103_and_filtering() -> Result<()> {
    let mut db101 = LinkedDatabase::default();
    db101.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("F1".to_string()),
            FieldValue::String("C1".to_string()),
            FieldValue::String("f.txt".to_string()),
            FieldValue::Long(1),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(1),
        ]),
    );
    db101.add_record("File", Record::with_fields(vec![FieldValue::Null]));
    crate::check!(files::validate_ice101(&db101).is_none());
    db101.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("FZero".to_string()),
            FieldValue::String("C1".to_string()),
            FieldValue::String("z.txt".to_string()),
            FieldValue::Long(1),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(0),
        ]),
    );
    crate::check!(files::validate_ice101(&db101).is_some());

    let mut db103 = LinkedDatabase::default();
    for icon_idx in [None, Some(0i16)] {
        db103.add_record(
            "Shortcut",
            Record::with_fields(vec![
                FieldValue::String("S".to_string()),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                icon_idx.map_or(FieldValue::Null, FieldValue::Short),
            ]),
        );
    }
    crate::check!(ui::validate_ice103(&db103).is_none());
    db103.add_record(
        "Shortcut",
        Record::with_fields(vec![
            FieldValue::String("SBad".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(-1),
        ]),
    );
    crate::check!(ui::validate_ice103(&db103).is_some());

    // Filtered Linker validation: error, suppression, whitelist, and warning collection
    crate::check!(
        Linker::run_ice_validations_filtered(&db103, &["ICE103".to_string()], &[]).is_err()
    );
    crate::check!(Linker::run_ice_validations_filtered(
        &db103,
        &["ICE103".to_string()],
        &["ice103".to_string()]
    )
    .is_ok());
    crate::check!(
        Linker::run_ice_validations_filtered(&db103, &["ICE99".to_string()], &[]).is_ok()
    );
    crate::check!(Linker::run_ice_validations(&db103).is_err());

    let mut db_warn = LinkedDatabase::default();
    db_warn.add_record(
        "Registry",
        Record::with_fields(vec![
            FieldValue::String("R1".to_string()),
            FieldValue::Short(0),
            FieldValue::String(r"CLSID\{11111111-1111-1111-1111-111111111111}".to_string()),
        ]),
    );
    let warnings = Linker::run_ice_validations_filtered(&db_warn, &["ICE33".to_string()], &[])?;
    crate::check_eq!(warnings.len(), 1);
    Ok(())
}

/// Verifies `ICE80` cross-architecture component, directory, `InstallerVersion`, and PE payload checks.
#[test]
fn test_ice80_cross_architecture_and_pe_validation() {
    let mut db_bad_comp = LinkedDatabase::default();
    db_bad_comp.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("ProductPlatform".to_string()),
            FieldValue::String("x86".to_string()),
        ]),
    );
    db_bad_comp.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("Comp64In32".to_string()),
            FieldValue::Null,
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Short(0x0100),
        ]),
    );
    assert!(advanced::validate_ice80(&db_bad_comp).is_some());

    let mut db_bad_dir = LinkedDatabase::default();
    for (k, v) in [
        ("SummaryTemplate", "Intel;1033"),
        ("ProductPlatform", "x64"),
        ("Manufacturer", "Acme"),
    ] {
        db_bad_dir.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String(k.to_string()),
                FieldValue::String(v.to_string()),
            ]),
        );
    }
    db_bad_dir.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("CompValid32".to_string()),
            FieldValue::Null,
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Short(0),
        ]),
    );
    db_bad_dir.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("Comp32In64Dir".to_string()),
            FieldValue::Null,
            FieldValue::String("ProgramFiles64Folder".to_string()),
            FieldValue::Short(0),
        ]),
    );
    assert!(advanced::validate_ice80(&db_bad_dir).is_some());

    let mut db_bad_iv = LinkedDatabase::default();
    for (k, v) in [("ModulePlatform", "arm64"), ("InstallerVersion", "200")] {
        db_bad_iv.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String(k.to_string()),
                FieldValue::String(v.to_string()),
            ]),
        );
    }
    assert!(advanced::validate_ice80(&db_bad_iv).is_some());
}

/// Verifies `ICE80` `_BoundFilePeArch` native vs CLR and cross-architecture PE checks.
#[test]
fn test_ice80_bound_pe_validation() {
    let mut db_bad_pe = LinkedDatabase::default();
    db_bad_pe.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("Comp32".to_string()),
            FieldValue::Null,
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Short(0),
        ]),
    );
    db_bad_pe.add_record(
        "_BoundFilePeArch",
        Record::with_fields(vec![
            FieldValue::String("Native64Exe".to_string()),
            FieldValue::String("Comp32".to_string()),
            FieldValue::String("x64".to_string()),
            FieldValue::Short(0),
        ]),
    );
    assert!(advanced::validate_ice80(&db_bad_pe).is_some());

    for (pkg_plat, pe_arch) in [("x64", "arm64"), ("arm64", "x64")] {
        let mut db_mismatch_pe = LinkedDatabase::default();
        db_mismatch_pe.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("Platform".to_string()),
                FieldValue::String(pkg_plat.to_string()),
            ]),
        );
        db_mismatch_pe.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String("Comp64".to_string()),
                FieldValue::Null,
                FieldValue::String("TARGETDIR".to_string()),
                FieldValue::Short(0x0100),
            ]),
        );
        db_mismatch_pe.add_record(
            "_BoundFilePeArch",
            Record::with_fields(vec![
                FieldValue::String("BinExe".to_string()),
                FieldValue::String("Comp64".to_string()),
                FieldValue::String(pe_arch.to_string()),
                FieldValue::Short(0),
            ]),
        );
        assert!(advanced::validate_ice80(&db_mismatch_pe).is_some());
    }

    let mut db_valid_arm64 = LinkedDatabase::default();
    for (k, v) in [("ProductPlatform", "arm64"), ("InstallerVersion", "500")] {
        db_valid_arm64.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String(k.to_string()),
                FieldValue::String(v.to_string()),
            ]),
        );
    }
    db_valid_arm64.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("CompArm64".to_string()),
            FieldValue::Null,
            FieldValue::String("ProgramFiles64Folder".to_string()),
            FieldValue::Short(0x0100),
        ]),
    );
    for (id, arch, clr) in [
        ("Arm64Exe", "arm64", 0),
        ("NativeX86", "x86", 0),
        ("ClrExe", "x86", 1),
    ] {
        db_valid_arm64.add_record(
            "_BoundFilePeArch",
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                FieldValue::String("CompArm64".to_string()),
                FieldValue::String(arch.to_string()),
                FieldValue::Short(clr),
            ]),
        );
    }
    assert!(advanced::validate_ice80(&db_valid_arm64).is_none());
}
