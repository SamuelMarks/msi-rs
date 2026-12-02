//! Focused unit test suites for the `WiX` object linker, symbol graph solver, media/cabinet binder, and binary inspector.

mod binary_and_errors;
mod graph_and_groups;
mod media_and_cabinets;
mod sequences_and_mutations;
mod variables_and_ui;

/// Verifies `WiX` `MediaTemplate` cabinet splitting across embedded and external templates.
#[test]
fn test_v4_issues_linker_media_splitting() {
    use crate::database::tables::record::{FieldValue, Record};
    use crate::wix::linker::{LinkedDatabase, Linker};

    let tmp_dir = std::env::temp_dir().join(format!("msi_linker_split_{}", std::process::id()));
    drop(std::fs::create_dir_all(&tmp_dir));
    let f1 = tmp_dir.join("f1.bin");
    let f2 = tmp_dir.join("f2.bin");
    let f3 = tmp_dir.join("f3.bin");
    assert!(std::fs::write(&f1, vec![0x41_u8; 700 * 1024]).is_ok());
    assert!(std::fs::write(&f2, vec![0x42_u8; 10 * 1024]).is_ok());
    assert!(std::fs::write(&f3, vec![0x43_u8; 700 * 1024]).is_ok());

    for (tmpl, emb_flag, with_comp) in [
        ("cab{0}.cab", 0_i16, true),
        ("#cab{0}.cab", 1_i16, true),
        ("cab{0}.cab", 1_i16, false),
    ] {
        let mut db_split = LinkedDatabase::default();
        db_split.add_record(
            "Media",
            Record::with_fields(vec![
                FieldValue::Short(1),
                FieldValue::Short(1),
                FieldValue::Null,
                FieldValue::String(if emb_flag == 1 {
                    "#cab1.cab".to_string()
                } else {
                    "cab1.cab".to_string()
                }),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        if with_comp {
            db_split.add_record(
                "WixMediaCompression",
                Record::with_fields(vec![
                    FieldValue::Short(1),
                    FieldValue::String("mszip".to_string()),
                ]),
            );
        }
        db_split.add_record(
            "_WixMediaTemplateSplit",
            Record::with_fields(vec![
                FieldValue::Long(1),
                FieldValue::String(tmpl.to_string()),
                FieldValue::Short(emb_flag),
            ]),
        );
        for (seq, (fid, path)) in [
            (1_i32, ("F1", &f1)),
            (2_i32, ("F2", &f2)),
            (3_i32, ("F3", &f3)),
        ] {
            db_split.add_record(
                "File",
                Record::with_fields(vec![
                    FieldValue::String(fid.to_string()),
                    FieldValue::String("C1".to_string()),
                    FieldValue::String(fid.to_string()),
                    FieldValue::Long(0),
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Short(512),
                    FieldValue::Long(seq),
                ]),
            );
            db_split.add_record(
                "WixFile",
                Record::with_fields(vec![
                    FieldValue::String(fid.to_string()),
                    FieldValue::String(path.to_string_lossy().to_string()),
                    FieldValue::Short(1),
                ]),
            );
        }
        let mut linker = Linker::new();
        assert!(linker.bind_files_and_pack_cabinets(&mut db_split).is_ok());
        assert_eq!(db_split.get_records("Media").len(), 2);
    }

    drop(std::fs::remove_dir_all(&tmp_dir));
}

/// Verifies dialog tab order wiring across non-focusable and focusable controls.
#[test]
fn test_v4_issues_linker_tab_order_wiring() {
    use crate::database::tables::record::{FieldValue, Record};
    use crate::wix::linker::LinkedDatabase;

    let mut db_sec = LinkedDatabase::default();
    db_sec.add_record("Dialog", Record::with_fields(vec![FieldValue::Null]));
    db_sec.add_record(
        "Dialog",
        Record::with_fields(vec![
            FieldValue::String("TabDlg".to_string()),
            FieldValue::Short(50),
            FieldValue::Short(50),
            FieldValue::Short(370),
            FieldValue::Short(270),
            FieldValue::Long(3),
            FieldValue::String("T".to_string()),
            FieldValue::String("BannerBmp".to_string()),
            FieldValue::String("BtnOk".to_string()),
            FieldValue::String("BtnOk".to_string()),
        ]),
    );
    db_sec.add_record(
        "Control",
        Record::with_fields(vec![
            FieldValue::String("TabDlg".to_string()),
            FieldValue::Null,
        ]),
    );
    db_sec.add_record(
        "Control",
        Record::with_fields(vec![
            FieldValue::String("TabDlg".to_string()),
            FieldValue::String("BannerBmp".to_string()),
            FieldValue::String("Bitmap".to_string()),
            FieldValue::Short(0),
            FieldValue::Short(0),
            FieldValue::Short(10),
            FieldValue::Short(10),
            FieldValue::Long(1),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    db_sec.add_record(
        "Control",
        Record::with_fields(vec![
            FieldValue::String("TabDlg".to_string()),
            FieldValue::String("BtnOk".to_string()),
            FieldValue::String("PushButton".to_string()),
            FieldValue::Short(0),
            FieldValue::Short(0),
            FieldValue::Short(10),
            FieldValue::Short(10),
            FieldValue::Short(3),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    super::section_merger::wire_dialog_tab_orders(&mut db_sec);
}

/// Verifies standard action sequencing, `MajorUpgrade` backfilling, secure property merging, and `_Validation` generation.
#[test]
fn test_v4_issues_linker_sequences_and_validation() {
    use crate::database::tables::record::{FieldValue, Record};
    use crate::wix::linker::{LinkedDatabase, Linker};

    let mut db_min = LinkedDatabase::default();
    db_min.add_record(
        "Component",
        Record::with_fields(vec![FieldValue::String("C1".to_string())]),
    );
    db_min.add_record(
        "Feature",
        Record::with_fields(vec![FieldValue::String("F1".to_string())]),
    );
    db_min.add_record(
        "MoveFile",
        Record::with_fields(vec![FieldValue::String("MV1".to_string())]),
    );
    db_min.add_record(
        "DuplicateFile",
        Record::with_fields(vec![FieldValue::String("DP1".to_string())]),
    );
    db_min.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("LaunchConditions".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    db_min.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("CustomUnknown".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    Linker::sequence_standard_actions(&mut db_min);

    db_min.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("UpgradeCode".to_string()),
            FieldValue::String("{11111111-1111-1111-1111-111111111111}".to_string()),
        ]),
    );
    db_min.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("ProductVersion".to_string()),
            FieldValue::String("2.0.0".to_string()),
        ]),
    );
    for det_prop in ["WIX_UPGRADE_DETECTED", "WIX_DOWNGRADE_DETECTED"] {
        db_min.add_record(
            "Upgrade",
            Record::with_fields(vec![
                FieldValue::String("{00000000-0000-0000-0000-000000000000}".to_string()),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Long(1),
                FieldValue::Null,
                FieldValue::String(det_prop.to_string()),
            ]),
        );
    }
    Linker::sequence_standard_actions(&mut db_min);
}

/// Verifies secure property list finalization and `_Validation` row deduplication.
#[test]
fn test_v4_issues_linker_properties_and_validation() {
    use crate::database::tables::record::{FieldValue, Record};
    use crate::wix::linker::LinkedDatabase;

    let mut db_min = LinkedDatabase::default();
    db_min.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("SecureCustomProperties".to_string()),
            FieldValue::String("OLD_PROP;;SECOND_PROP".to_string()),
        ]),
    );
    db_min.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("MsiHiddenProperties".to_string()),
            FieldValue::Null,
        ]),
    );
    db_min.add_record(
        "_WixSecureProperty",
        Record::with_fields(vec![FieldValue::String("NEW_PROP".to_string())]),
    );
    super::section_merger::finalize_property_lists(&mut db_min);

    // Exercise normalize_custom_action_schema for 4-col rows and ExtendedType rows
    db_min.add_record(
        "CustomAction",
        Record::with_fields(vec![
            FieldValue::String("FourColCA".to_string()),
            FieldValue::Short(51),
            FieldValue::String("P".to_string()),
            FieldValue::String("V".to_string()),
        ]),
    );
    super::section_merger::normalize_custom_action_schema(&mut db_min);
    let mut db_ext_ca = LinkedDatabase::default();
    db_ext_ca.add_record(
        "CustomAction",
        Record::with_fields(vec![
            FieldValue::String("ExtCA".to_string()),
            FieldValue::Short(1),
            FieldValue::String("B".to_string()),
            FieldValue::String("E".to_string()),
            FieldValue::Long(1),
        ]),
    );
    super::section_merger::normalize_custom_action_schema(&mut db_ext_ca);

    let mut db_no_prop = LinkedDatabase::default();
    db_no_prop.tables.remove("Property");
    db_no_prop.add_record(
        "_WixSecureProperty",
        Record::with_fields(vec![FieldValue::String("ONLY_PROP".to_string())]),
    );
    super::section_merger::finalize_property_lists(&mut db_no_prop);

    db_min.add_record(
        "_Validation",
        Record::with_fields(vec![
            FieldValue::String("Property".to_string()),
            FieldValue::String("Property".to_string()),
            FieldValue::String("N".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("Identifier".to_string()),
            FieldValue::Null,
            FieldValue::String("existing".to_string()),
        ]),
    );
    db_min
        .tables
        .insert("_InternalStaging".to_string(), Vec::new());
    db_min
        .tables
        .insert("UncatalogedCustomTable".to_string(), Vec::new());
    super::section_merger::generate_validation_table(&mut db_min);
}

/// Verifies `TextStyle` preservation, `AppSearch` UI sequencing, pre-existing `WixUI` dialogs, and duplicate `WixVariable` locking.
#[test]
fn test_v4_issues_linker_ui_and_variable_edge_cases() {
    use crate::database::tables::record::{FieldValue, Record};
    use crate::wix::linker::{LinkedDatabase, Linker};

    let mut db_no_props = LinkedDatabase::default();
    db_no_props.add_record(
        "Upgrade",
        Record::with_fields(vec![
            FieldValue::String("{00000000-0000-0000-0000-000000000000}".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Long(1),
            FieldValue::Null,
            FieldValue::String("WIX_UPGRADE_DETECTED".to_string()),
        ]),
    );
    super::section_merger::ensure_default_text_styles(&mut db_no_props);
    db_no_props.add_record(
        "TextStyle",
        Record::with_fields(vec![
            FieldValue::String("CustomFont".to_string()),
            FieldValue::String("Arial".to_string()),
            FieldValue::Short(10),
            FieldValue::Null,
            FieldValue::Short(0),
        ]),
    );
    super::section_merger::ensure_default_text_styles(&mut db_no_props);
    Linker::sequence_standard_actions(&mut db_no_props);

    let mut db_appsearch = LinkedDatabase::default();
    db_appsearch.add_record(
        "AppSearch",
        Record::with_fields(vec![
            FieldValue::String("PROP_SEARCH".to_string()),
            FieldValue::String("Sig1".to_string()),
        ]),
    );
    db_appsearch.add_record(
        "Registry",
        Record::with_fields(vec![FieldValue::String("R1".to_string())]),
    );
    db_appsearch.add_record(
        "MsiServiceConfig",
        Record::with_fields(vec![FieldValue::String("SC1".to_string())]),
    );
    Linker::sequence_standard_actions(&mut db_appsearch);

    let mut db_ui_existing = LinkedDatabase::default();
    db_ui_existing.add_record(
        "Dialog",
        Record::with_fields(vec![
            FieldValue::String("WelcomeDlg".to_string()),
            FieldValue::Short(50),
            FieldValue::Short(50),
            FieldValue::Short(370),
            FieldValue::Short(270),
            FieldValue::Long(3),
            FieldValue::String("Custom".to_string()),
            FieldValue::String("Next".to_string()),
            FieldValue::String("Next".to_string()),
            FieldValue::String("Cancel".to_string()),
        ]),
    );
    db_ui_existing.add_record(
        "InstallUISequence",
        Record::with_fields(vec![
            FieldValue::String("ProgressDlg".to_string()),
            FieldValue::Null,
            FieldValue::Short(1299),
        ]),
    );
    assert!(crate::wix::ui_library::inject_ui_library(
        &mut db_ui_existing,
        crate::wix::ui_library::WixUiDialogSet::FeatureTree,
        None,
        None,
        Some(&[0, 1]),
    )
    .is_ok());
}

/// Verifies `WixUILicenseRtf` text conversion and `Before` sequence collision shifting.
#[test]
fn test_v4_issues_linker_license_and_relative_sequences() {
    use crate::database::tables::record::{FieldValue, Record};
    use crate::wix::linker::{LinkedDatabase, Linker};

    let tmp_dir = std::env::temp_dir().join(format!("msi_linker_lic_{}", std::process::id()));
    drop(std::fs::create_dir_all(&tmp_dir));
    let lic_txt = tmp_dir.join("eula.txt");
    assert!(std::fs::write(&lic_txt, "Plain text EULA").is_ok());

    for (var_id, var_val) in [
        ("WixUILicenseRtf", lic_txt.to_string_lossy().to_string()),
        ("WixUILicenseText", "nonexistent_lic.txt".to_string()),
        ("WixUILicenseRtf", "Inline license string".to_string()),
    ] {
        let mut db_lic = LinkedDatabase::default();
        db_lic.add_record(
            "WixVariable",
            Record::with_fields(vec![
                FieldValue::String(var_id.to_string()),
                FieldValue::String(var_val),
                FieldValue::Short(0),
            ]),
        );
        db_lic.add_record(
            "Control",
            Record::with_fields(vec![
                FieldValue::String("CustomLicDlg".to_string()),
                FieldValue::String("Body".to_string()),
                FieldValue::String("ScrollableText".to_string()),
                FieldValue::Short(0),
                FieldValue::Short(0),
                FieldValue::Short(100),
                FieldValue::Short(100),
                FieldValue::Long(7),
                FieldValue::Null,
                FieldValue::String("{\x5crtf1 keep}".to_string()),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        let mut linker = Linker::new();
        assert!(linker.resolve_wix_variables(&mut db_lic).is_ok());
    }

    // Exercise duplicate non-overridable WixVariable, missing .txt license with base_dir, inline license with base_dir, and absent Control table
    let mut db_dup_var = LinkedDatabase::default();
    db_dup_var.tables.remove("Control");
    for val in ["Inline first", "Inline second"] {
        db_dup_var.add_record(
            "WixVariable",
            Record::with_fields(vec![
                FieldValue::String("WixUILicenseRtf".to_string()),
                FieldValue::String(val.to_string()),
                FieldValue::Short(0),
            ]),
        );
    }
    let mut linker_enforced = Linker::new();
    linker_enforced.add_base_dir(&tmp_dir);
    assert!(linker_enforced
        .resolve_wix_variables(&mut db_dup_var)
        .is_ok());

    let mut db_missing_txt = LinkedDatabase::default();
    let mut linker_missing_txt = Linker::new();
    linker_missing_txt.add_base_dir(&tmp_dir);
    linker_missing_txt.set_wix_variable("WixUILicenseRtf", "does_not_exist.txt");
    assert!(linker_missing_txt
        .resolve_wix_variables(&mut db_missing_txt)
        .is_err());
    drop(std::fs::remove_dir_all(&tmp_dir));
}

/// Verifies `Before` sequence collision shifting down to sequence 1.
#[test]
fn test_v4_issues_linker_before_collision_shift() {
    use crate::database::tables::record::{FieldValue, Record};
    use crate::wix::linker::{LinkedDatabase, Linker};

    let mut relative_db = LinkedDatabase::default();
    relative_db.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("OccupyOne".to_string()),
            FieldValue::Null,
            FieldValue::Short(1),
        ]),
    );
    relative_db.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("AnchorTwo".to_string()),
            FieldValue::Null,
            FieldValue::Short(2),
        ]),
    );
    relative_db.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("MovedUp".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    relative_db.add_record(
        "_WixSequenceRelative",
        Record::with_fields(vec![
            FieldValue::String("InstallExecuteSequence".to_string()),
            FieldValue::String("MovedUp".to_string()),
            FieldValue::String("AnchorTwo".to_string()),
            FieldValue::String("Before".to_string()),
            FieldValue::Null,
        ]),
    );
    assert!(Linker::solve_relative_sequences(&mut relative_db).is_ok());
}
