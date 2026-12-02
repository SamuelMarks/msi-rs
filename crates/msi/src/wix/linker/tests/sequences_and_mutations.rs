//! Standard directory/action sequencing, relative sequence DAG solver, embedded chainer, and mutation tests.

use super::super::{
    modularize_identifier, IceReport, IceSeverity, LinkedDatabase, Linker, MergeModule,
    STANDARD_DIRECTORIES, STANDARD_INSTALL_EXECUTE_ACTIONS,
};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use std::collections::{HashMap, HashSet};

/// Verifies standard directory resolution and conditional `InstallUISequence` / `RemoveShortcuts` injection.
#[test]
fn test_linker_directories_and_actions_edge_cases() {
    let mut db = LinkedDatabase::default();
    db.add_record("Directory", Record::with_fields(vec![FieldValue::Null]));
    for (id, parent, default_dir) in [
        ("CustomSubDir", "CommonAppDataFolder", "Sub"),
        ("EmptyParentDir", "", "Root"),
        ("UnknownParentChild", "CustomNonStandardParent", "Child"),
    ] {
        db.add_record(
            "Directory",
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                FieldValue::String(parent.to_string()),
                FieldValue::String(default_dir.to_string()),
            ]),
        );
    }
    db.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("C1".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );

    Linker::resolve_standard_directories(&mut db);
    let dirs = db.get_records("Directory");
    assert!(dirs
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("TARGETDIR".to_string()))));
    assert!(dirs
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("CommonAppDataFolder".to_string()))));

    db.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![FieldValue::Null]),
    );
    db.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("InstallValidate".to_string()),
            FieldValue::Null,
            FieldValue::Short(1400),
        ]),
    );
    db.add_record(
        "Dialog",
        Record::with_fields(vec![FieldValue::String("WelcomeDlg".to_string())]),
    );
    db.add_record(
        "InstallUISequence",
        Record::with_fields(vec![FieldValue::Null]),
    );
    db.add_record(
        "InstallUISequence",
        Record::with_fields(vec![
            FieldValue::String("CostFinalize".to_string()),
            FieldValue::Null,
            FieldValue::Short(1000),
        ]),
    );
    db.add_record(
        "Shortcut",
        Record::with_fields(vec![FieldValue::String("Sc1".to_string())]),
    );

    Linker::sequence_standard_actions(&mut db);
    assert!(db.get_records("InstallUISequence").len() > 2);
    assert!(db
        .get_records("InstallExecuteSequence")
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("RemoveShortcuts".to_string()))));
}

/// Verifies `execute_mutation` rejects missing rows on refresh and unsupported modify modes.
///
/// # Returns
///
/// `Ok(())` when refresh-miss, merge, and unknown modify-mode error branches behave as expected.
///
/// # Errors
///
/// Returns [`MsiError`] if `LinkedDatabase::new` fails.
#[test]
fn test_execute_mutation_error_branches_2() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    db.tables.insert(
        "Feature".to_string(),
        vec![Record::with_fields(vec![
            FieldValue::String("PK".to_string()),
            FieldValue::String("Val1".to_string()),
        ])],
    );
    let mut rec1 = Record::with_fields(vec![
        FieldValue::String("PK2".to_string()),
        FieldValue::String("Val2".to_string()),
    ]);
    crate::check!(db.execute_mutation("Feature", &mut rec1, 0).is_err());

    let mut rec2 = Record::with_fields(vec![
        FieldValue::String("PK".to_string()),
        FieldValue::String("Val2".to_string()),
    ]);
    crate::check!(db.execute_mutation("Feature", &mut rec2, 5).is_err());
    let mut rec3 = Record::with_fields(vec![
        FieldValue::String("PK".to_string()),
        FieldValue::String("Val2".to_string()),
    ]);
    db.execute_mutation("Feature", &mut rec3, 8)?;
    Ok(())
}

/// Verifies `execute_mutation` mode `0` (`REFRESH`) reloads field values from an existing primary key row.
///
/// # Returns
///
/// `Ok(())` when `rec1` refreshes column `1` from `"Val1"`.
///
/// # Errors
///
/// Returns [`MsiError`] if `LinkedDatabase::new` or refresh fails.
#[test]
fn test_execute_mutation_refresh_found() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    db.tables.insert(
        "Feature".to_string(),
        vec![Record::with_fields(vec![
            FieldValue::String("PK".to_string()),
            FieldValue::String("Val1".to_string()),
        ])],
    );
    let mut rec1 = Record::with_fields(vec![
        FieldValue::String("PK".to_string()),
        FieldValue::String("Val2".to_string()),
    ]);
    db.execute_mutation("Feature", &mut rec1, 0)?;
    crate::check_eq!(rec1.get(1), Some(&FieldValue::String("Val1".to_string())));
    Ok(())
}

/// Verifies `execute_mutation` across `INSERT` (1), `UPDATE` (2), `REPLACE` (4), `MERGE` (5), and `DELETE` (6) modes.
///
/// # Returns
///
/// `Ok(())` when all supported modify modes and primary-key conflict checks succeed.
///
/// # Errors
///
/// Returns [`MsiError`] if a valid mutation fails.
#[test]
fn test_execute_mutation_comprehensive() -> Result<()> {
    let mut db = LinkedDatabase::new()?;

    let mut rec1 = Record::with_fields(vec![
        FieldValue::String("A".to_string()),
        FieldValue::String("Val1".to_string()),
    ]);
    let mut rec2 = Record::with_fields(vec![
        FieldValue::String("B".to_string()),
        FieldValue::String("Val2".to_string()),
    ]);
    let mut rec1_update = Record::with_fields(vec![
        FieldValue::String("A".to_string()),
        FieldValue::String("Val3".to_string()),
    ]);

    db.execute_mutation("Property", &mut rec1.clone(), 1)?;
    crate::check!(db
        .execute_mutation("Property", &mut rec1.clone(), 1)
        .is_err());

    db.execute_mutation("Property", &mut rec1_update, 2)?;
    crate::check!(db
        .execute_mutation("Property", &mut rec2.clone(), 2)
        .is_err());

    db.execute_mutation("Property", &mut rec1.clone(), 4)?;
    db.execute_mutation("Property", &mut rec2, 4)?;

    let mut rec3 = Record::with_fields(vec![
        FieldValue::String("C".to_string()),
        FieldValue::String("Val3".to_string()),
    ]);
    db.execute_mutation("Property", &mut rec1.clone(), 5)?;
    db.execute_mutation("Property", &mut rec3.clone(), 5)?;

    db.execute_mutation("Property", &mut rec3.clone(), 6)?;
    crate::check!(db.execute_mutation("Property", &mut rec3, 6).is_err());
    crate::check!(db.execute_mutation("Property", &mut rec1, 99).is_err());

    db.tables.insert("NoPKTable".to_string(), vec![]);
    let mut rec_nopk = Record::with_fields(vec![FieldValue::String("X".to_string())]);
    db.execute_mutation("NoPKTable", &mut rec_nopk.clone(), 1)?;
    crate::check!(db.execute_mutation("NoPKTable", &mut rec_nopk, 2).is_err());
    Ok(())
}

/// Verifies `MergeModule` sequence action merging handles non-short base sequences and missing base actions.
///
/// # Returns
///
/// `Ok(())` when `db.merge_module` merges `ModuleInstallExecuteSequence` rows cleanly.
///
/// # Errors
///
/// Returns [`MsiError`] if `LinkedDatabase::new` or `merge_module` fails.
#[test]
fn test_merge_module_sequence_edge_cases() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    let mut module_db = LinkedDatabase::default();

    db.tables.insert(
        "InstallExecuteSequence".to_string(),
        vec![Record::with_fields(vec![
            FieldValue::String("ExistingAction".to_string()),
            FieldValue::Null,
            FieldValue::String("NotAShort".to_string()),
            FieldValue::Null,
        ])],
    );

    module_db.tables.insert(
        "ModuleInstallExecuteSequence".to_string(),
        vec![
            Record::with_fields(vec![
                FieldValue::String("Action1".to_string()),
                FieldValue::String("Cond".to_string()),
                FieldValue::Null,
                FieldValue::Null,
            ]),
            Record::with_fields(vec![
                FieldValue::String("Action2".to_string()),
                FieldValue::Null,
                FieldValue::String("ExistingAction".to_string()),
                FieldValue::Short(1),
                FieldValue::Null,
            ]),
            Record::with_fields(vec![
                FieldValue::String("Action3".to_string()),
                FieldValue::Null,
                FieldValue::String("NonExistentAction".to_string()),
                FieldValue::Short(1),
                FieldValue::Null,
            ]),
        ],
    );

    let module = MergeModule {
        id: "Mod.Guid".to_string(),
        language: 1033,
        version: "1.0.0.0".to_string(),
        database: module_db,
    };
    db.merge_module(&module, "Feature1", "TARGETDIR", &HashMap::new())?;

    let ignore: HashSet<String> = HashSet::new();
    let expected = modularize_identifier("Action1", "Mod.Guid", &ignore);
    crate::check!(expected.contains("Action1"));
    Ok(())
}

/// Verifies `IceReport`, `IceSeverity`, `StandardDirectory`, `StandardActionOrder`, and `MergeModule` trait impls.
#[test]
fn test_linker_types_derives_and_display() {
    let std_dir = STANDARD_DIRECTORIES.first().cloned();
    assert_eq!(std_dir.as_ref(), STANDARD_DIRECTORIES.first());
    assert!(format!("{std_dir:?}").contains("StandardDirectory"));

    let std_act = STANDARD_INSTALL_EXECUTE_ACTIONS.first().cloned();
    assert_eq!(std_act.as_ref(), STANDARD_INSTALL_EXECUTE_ACTIONS.first());
    assert!(format!("{std_act:?}").contains("StandardActionOrder"));

    let rep = IceReport {
        ice: "ICE01".to_string(),
        is_error: false,
        message: "Test message".to_string(),
        table: None,
        column: None,
    };
    let rep2 = rep.clone();
    assert_eq!(rep, rep2);
    assert_eq!(IceSeverity::Error, IceSeverity::Error);
    assert_ne!(IceSeverity::Error, IceSeverity::Warning);
    assert!(format!("{rep:?}").contains("ICE01"));

    let db = LinkedDatabase::default();
    let db2 = db.clone();
    assert!(format!("{db2:?}").contains("Database"));

    let msm = MergeModule::from_database(db);
    let msm2 = msm.clone();
    assert_eq!(msm.id, msm2.id);
    assert!(format!("{msm:?}").contains("MergeModule"));
}

/// Verifies `InstallExecuteSequence` places `InstallInitialize < InstallFiles < InstallFinalize`.
#[test]
fn test_linker_install_execute_sequence_ordering() {
    let mut db = LinkedDatabase::default();
    Linker::sequence_standard_actions(&mut db);

    let ies = db.get_records("InstallExecuteSequence");
    let seq_of = |action: &str| -> Option<i16> {
        ies.iter().find_map(|r| {
            if r.get(0) == Some(&FieldValue::String(action.to_string())) {
                if let Some(FieldValue::Short(s)) = r.get(2) {
                    return Some(*s);
                }
            }
            None
        })
    };

    let init = seq_of("InstallInitialize").unwrap_or(0);
    let files = seq_of("InstallFiles").unwrap_or(0);
    let fin = seq_of("InstallFinalize").unwrap_or(0);
    assert!(init > 0);
    assert!(init < files);
    assert!(files < fin);
}

/// Verifies `add_or_merge_record` permits identical actions in `InstallUISequence` when conditions differ.
///
/// # Returns
///
/// `Ok(())` when disjoint conditional dialog rows coexist and identical duplicates merge.
///
/// # Errors
///
/// Returns [`MsiError`] if non-conflicting row merging unexpectedly fails.
#[test]
fn test_linker_disjoint_conditions_sequence_collision() -> Result<()> {
    let mut db = LinkedDatabase::default();

    let r_simple = Record::with_fields(vec![
        FieldValue::String("Dlg_VerifyReady".to_string()),
        FieldValue::String(r#"SETUP_MODE="Simple""#.to_string()),
        FieldValue::Short(1000),
    ]);
    let r_advanced = Record::with_fields(vec![
        FieldValue::String("Dlg_VerifyReady".to_string()),
        FieldValue::String(r#"SETUP_MODE="Advanced""#.to_string()),
        FieldValue::Short(1000),
    ]);
    let r_conflict = Record::with_fields(vec![
        FieldValue::String("Dlg_VerifyReady".to_string()),
        FieldValue::String(r#"SETUP_MODE="Simple""#.to_string()),
        FieldValue::Short(2000),
    ]);

    db.add_or_merge_record("InstallUISequence", r_simple.clone())?;
    db.add_or_merge_record("InstallUISequence", r_advanced)?;
    crate::check_eq!(db.get_records("InstallUISequence").len(), 2);

    db.add_or_merge_record("InstallUISequence", r_simple)?;
    crate::check_eq!(db.get_records("InstallUISequence").len(), 2);

    crate::check!(matches!(
        db.add_or_merge_record("InstallUISequence", r_conflict),
        Err(MsiError::WixLinker { .. })
    ));
    Ok(())
}

/// Verifies `sequence_standard_actions` conditionally emits service, environment, folder, file, and INI actions.
#[test]
fn test_sequence_standard_actions_service_env_and_ini_triggers() {
    let mut db_empty = LinkedDatabase::default();
    Linker::sequence_standard_actions(&mut db_empty);
    let ies_empty = db_empty.get_records("InstallExecuteSequence");
    assert!(!ies_empty
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("StartServices".to_string()))));
    assert!(!ies_empty
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("WriteEnvironmentStrings".to_string()))));

    let mut db_full = LinkedDatabase::default();
    db_full.add_record(
        "ServiceInstall",
        Record::with_fields(vec![FieldValue::String("Svc1".to_string())]),
    );
    db_full.add_record(
        "Environment",
        Record::with_fields(vec![FieldValue::String("Env1".to_string())]),
    );
    db_full.add_record(
        "CreateFolder",
        Record::with_fields(vec![
            FieldValue::String("DataFolder".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    db_full.add_record(
        "RemoveFolder",
        Record::with_fields(vec![FieldValue::String("RemFolder".to_string())]),
    );
    db_full.add_record(
        "RemoveFile",
        Record::with_fields(vec![FieldValue::String("RemFile".to_string())]),
    );
    db_full.add_record(
        "MoveFile",
        Record::with_fields(vec![FieldValue::String("MovFile".to_string())]),
    );
    db_full.add_record(
        "IniFile",
        Record::with_fields(vec![FieldValue::String("Ini1".to_string())]),
    );

    Linker::sequence_standard_actions(&mut db_full);
    let ies = db_full.get_records("InstallExecuteSequence");
    for expected in [
        "StopServices",
        "DeleteServices",
        "InstallServices",
        "StartServices",
        "WriteEnvironmentStrings",
        "CreateFolders",
        "RemoveFolders",
        "RemoveFiles",
        "MoveFiles",
        "WriteIniValues",
    ] {
        assert!(
            ies.iter()
                .any(|r| r.get(0) == Some(&FieldValue::String(expected.to_string()))),
            "missing expected standard action {expected}"
        );
    }
}

/// Verifies `validate_embedded_chainers` checks `Binary`, `File`, `Type`, and `Condition` syntax.
///
/// # Returns
///
/// `Ok(())` when valid chainers pass and invalid chainers return [`MsiError::WixLinker`].
///
/// # Errors
///
/// Returns [`MsiError`] if valid chainer records fail validation.
#[test]
fn test_validate_embedded_chainers_binary_file_and_condition_rules() -> Result<()> {
    let mut chainer_db = LinkedDatabase::default();
    Linker::validate_embedded_chainers(&chainer_db)?;

    chainer_db.add_record(
        "MsiEmbeddedChainer",
        Record::with_fields(vec![
            FieldValue::String("Chainer1".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("MissingBinary".to_string()),
            FieldValue::Long(1),
        ]),
    );
    crate::check!(matches!(
        Linker::validate_embedded_chainers(&chainer_db),
        Err(MsiError::WixLinker { ref message }) if message.contains("MissingBinary")
    ));

    chainer_db.add_record(
        "Binary",
        Record::with_fields(vec![
            FieldValue::String("MissingBinary".to_string()),
            FieldValue::Null,
        ]),
    );
    Linker::validate_embedded_chainers(&chainer_db)?;

    chainer_db.add_record(
        "MsiEmbeddedChainer",
        Record::with_fields(vec![
            FieldValue::String("ChainerExe".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("MissingFileKey".to_string()),
            FieldValue::Long(2),
        ]),
    );
    crate::check!(matches!(
        Linker::validate_embedded_chainers(&chainer_db),
        Err(MsiError::WixLinker { ref message }) if message.contains("MissingFileKey")
    ));

    chainer_db.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("MissingFileKey".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    chainer_db.add_record("Binary", Record::with_fields(vec![FieldValue::Null]));
    chainer_db.add_record("File", Record::with_fields(vec![FieldValue::Null]));
    for row in [
        vec![FieldValue::Null],
        vec![
            FieldValue::String("ChainerNoSrc".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Long(1),
        ],
        vec![
            FieldValue::String("ChainerShortType".to_string()),
            FieldValue::String("NOT Installed".to_string()),
            FieldValue::Null,
            FieldValue::String("MissingBinary".to_string()),
            FieldValue::Short(1),
        ],
        vec![
            FieldValue::String("ChainerFallbackType".to_string()),
            FieldValue::String("   ".to_string()),
            FieldValue::Null,
            FieldValue::String("MissingBinary".to_string()),
            FieldValue::Null,
        ],
    ] {
        chainer_db.add_record("MsiEmbeddedChainer", Record::with_fields(row));
    }
    Linker::validate_embedded_chainers(&chainer_db)?;
    Ok(())
}

/// Verifies `validate_embedded_chainers` rejects invalid chainer `Type` values and malformed `Condition` expressions.
#[test]
fn test_validate_embedded_chainers_invalid_type_and_condition() {
    let mut base_db = LinkedDatabase::default();
    base_db.add_record(
        "Binary",
        Record::with_fields(vec![
            FieldValue::String("ValidBin".to_string()),
            FieldValue::Null,
        ]),
    );

    let mut bad_type_db = base_db.clone();
    bad_type_db.add_record(
        "MsiEmbeddedChainer",
        Record::with_fields(vec![
            FieldValue::String("BadType".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("ValidBin".to_string()),
            FieldValue::Long(3),
        ]),
    );
    assert!(matches!(
        Linker::validate_embedded_chainers(&bad_type_db),
        Err(MsiError::WixLinker { ref message }) if message.contains("expected 1 (Binary) or 2 (File)")
    ));

    let mut bad_cond_db = base_db;
    bad_cond_db.add_record(
        "MsiEmbeddedChainer",
        Record::with_fields(vec![
            FieldValue::String("BadCond".to_string()),
            FieldValue::String("(NOT Installed".to_string()),
            FieldValue::Null,
            FieldValue::String("ValidBin".to_string()),
            FieldValue::Long(1),
        ]),
    );
    assert!(matches!(
        Linker::validate_embedded_chainers(&bad_cond_db),
        Err(MsiError::WixLinker { ref message }) if message.contains("invalid Condition syntax")
    ));
}

/// Populates `InstallUISequence` baseline rows for `OnExit` and collision-offset tests.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`].
fn populate_onexit_and_collision_ui_rows(db: &mut LinkedDatabase) {
    for (act, cond, seq) in [
        (
            "ActionCancel",
            Some("COND_MISMATCH_CANCEL"),
            FieldValue::Short(0),
        ),
        (
            "ActionCancel",
            Some("COND_MATCH_CANCEL"),
            FieldValue::Short(0),
        ),
        ("ActionError", None, FieldValue::Short(0)),
        ("ActionSuspend", None, FieldValue::Short(0)),
        ("ActionSuccess", None, FieldValue::Short(0)),
        ("ActionCollisionAfter", None, FieldValue::Short(1025)),
        ("ActionB", None, FieldValue::Short(1000)),
        ("ActionA", Some("COND_MISMATCH_A"), FieldValue::Short(1)),
        ("ActionA", Some("COND_MATCH_A"), FieldValue::Short(1)),
        ("ActionC", None, FieldValue::Short(1)),
        ("ActionCollisionBefore", None, FieldValue::Short(975)),
        ("ActionE", None, FieldValue::Short(1000)),
        ("ActionD", Some("COND_MISMATCH_D"), FieldValue::Short(1)),
        ("ActionD", Some("COND_MATCH_D"), FieldValue::Short(1)),
        ("ActionF", None, FieldValue::Short(1)),
        ("ActionNonShort1", None, FieldValue::Null),
        (
            "ActionNonShort2",
            None,
            FieldValue::String("InvalidSeq".to_string()),
        ),
    ] {
        db.add_record(
            "InstallUISequence",
            Record::with_fields(vec![
                FieldValue::String(act.to_string()),
                cond.map_or(FieldValue::Null, |c| FieldValue::String(c.to_string())),
                seq,
            ]),
        );
    }
}

/// Populates `_WixSequenceRelative` constraints across UI, Admin, and Advt sequence tables.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`].
fn populate_relative_sequence_constraints(db: &mut LinkedDatabase) {
    for (tbl, act, anchor, pos, cond) in [
        (
            "InstallUISequence",
            "ActionA",
            "ActionB",
            "After",
            Some("COND_MATCH_A"),
        ),
        ("InstallUISequence", "ActionC", "ActionA", "After", None),
        ("InstallUISequence", "ActionC", "ActionB", "After", None),
        (
            "InstallUISequence",
            "ActionD",
            "ActionE",
            "Before",
            Some("COND_MATCH_D"),
        ),
        ("InstallUISequence", "ActionF", "ActionD", "Before", None),
        (
            "AdminUISequence",
            "CustomAdminAction",
            "CostInitialize",
            "After",
            None,
        ),
        (
            "AdminExecuteSequence",
            "CustomAdminExec",
            "InstallAdminPackage",
            "After",
            None,
        ),
        (
            "AdvtExecuteSequence",
            "CustomAdvtExec",
            "PublishProduct",
            "Before",
            None,
        ),
    ] {
        let mut fields = vec![
            FieldValue::String(tbl.to_string()),
            FieldValue::String(act.to_string()),
            FieldValue::String(anchor.to_string()),
            FieldValue::String(pos.to_string()),
        ];
        if let Some(c) = cond {
            fields.push(FieldValue::String(c.to_string()));
        }
        db.add_record("_WixSequenceRelative", Record::with_fields(fields));
    }
    db.add_record(
        "InstallUISequence",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null, FieldValue::Null]),
    );
    db.add_record(
        "InstallUISequence",
        Record::with_fields(vec![
            FieldValue::String("CostFinalize".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    db.add_record(
        "_WixSequenceRelative",
        Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
}

/// Verifies `OnExit` anchor codes, multi-condition disambiguation, and collision offsets.
///
/// # Errors
///
/// Returns [`MsiError`] if acyclic constraint resolution fails.
#[test]
fn test_solve_relative_sequences_onexit_and_collision_offsets() -> Result<()> {
    let mut db = LinkedDatabase::default();
    for (act, anchor, cond) in [
        ("ActionCancel", "cancel", Some("COND_MATCH_CANCEL")),
        ("ActionError", "error", None),
        ("ActionSuspend", "suspend", None),
        ("ActionSuccess", "success", None),
    ] {
        let mut fields = vec![
            FieldValue::String("InstallUISequence".to_string()),
            FieldValue::String(act.to_string()),
            FieldValue::String(anchor.to_string()),
            FieldValue::String("OnExit".to_string()),
        ];
        if let Some(c) = cond {
            fields.push(FieldValue::String(c.to_string()));
        }
        db.add_record("_WixSequenceRelative", Record::with_fields(fields));
    }

    populate_onexit_and_collision_ui_rows(&mut db);
    populate_relative_sequence_constraints(&mut db);

    Linker::solve_relative_sequences(&mut db)?;
    let ui_seq = db.get_records("InstallUISequence");
    let find_seq = |act: &str, cond: Option<&str>| -> Option<i16> {
        ui_seq.iter().find_map(|r| {
            let (Some(FieldValue::String(a)), Some(FieldValue::Short(s))) = (r.get(0), r.get(2))
            else {
                return None;
            };
            let cond_ok = cond.is_none_or(|c| r.get(1) == Some(&FieldValue::String(c.to_string())));
            (a == act && cond_ok).then_some(*s)
        })
    };

    crate::check_eq!(
        find_seq("ActionCancel", Some("COND_MATCH_CANCEL")),
        Some(-2)
    );
    crate::check_eq!(
        find_seq("ActionCancel", Some("COND_MISMATCH_CANCEL")),
        Some(0)
    );
    crate::check_eq!(find_seq("ActionError", None), Some(-3));
    crate::check_eq!(find_seq("ActionSuspend", None), Some(-4));
    crate::check_eq!(find_seq("ActionSuccess", None), Some(-1));
    crate::check_eq!(find_seq("ActionA", Some("COND_MATCH_A")), Some(1026));
    crate::check_eq!(find_seq("ActionA", Some("COND_MISMATCH_A")), Some(1));
    crate::check_eq!(find_seq("ActionD", Some("COND_MATCH_D")), Some(974));
    crate::check_eq!(find_seq("ActionD", Some("COND_MISMATCH_D")), Some(1));
    crate::check_eq!(find_seq("NonExistentAction", None), None);
    Ok(())
}

/// Verifies `solve_relative_sequences` rejects cycles, handles `>= 6550` step=1 anchors, and resolves deferred unknown anchors.
///
/// # Returns
///
/// `Ok(())` when cycles fail with [`MsiError::WixLinker`] and deferred/high-sequence anchors resolve accurately.
///
/// # Errors
///
/// Returns [`MsiError`] if valid constraint resolution fails.
#[test]
fn test_solve_relative_sequences_cycle_and_deferred_anchor() -> Result<()> {
    let mut cycle_db = LinkedDatabase::default();
    cycle_db.add_record(
        "_WixSequenceRelative",
        Record::with_fields(vec![
            FieldValue::String("InstallExecuteSequence".to_string()),
            FieldValue::String("ActionOne".to_string()),
            FieldValue::String("ActionTwo".to_string()),
            FieldValue::String("After".to_string()),
        ]),
    );
    cycle_db.add_record(
        "_WixSequenceRelative",
        Record::with_fields(vec![
            FieldValue::String("InstallExecuteSequence".to_string()),
            FieldValue::String("ActionTwo".to_string()),
            FieldValue::String("ActionOne".to_string()),
            FieldValue::String("After".to_string()),
        ]),
    );
    crate::check!(matches!(
        Linker::solve_relative_sequences(&mut cycle_db),
        Err(MsiError::WixLinker { ref message }) if message.contains("cycle detected")
    ));

    let mut deferred_db = LinkedDatabase::default();
    deferred_db.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("InstallFinalize".to_string()),
            FieldValue::Null,
            FieldValue::Short(6600),
        ]),
    );
    deferred_db.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("PostFinalizeAction".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    deferred_db.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("DeferredAction".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    deferred_db.add_record(
        "_WixSequenceRelative",
        Record::with_fields(vec![
            FieldValue::String("InstallExecuteSequence".to_string()),
            FieldValue::String("DeferredAction".to_string()),
            FieldValue::String("PostFinalizeAction".to_string()),
            FieldValue::String("Before".to_string()),
        ]),
    );
    deferred_db.add_record(
        "_WixSequenceRelative",
        Record::with_fields(vec![
            FieldValue::String("InstallExecuteSequence".to_string()),
            FieldValue::String("PostFinalizeAction".to_string()),
            FieldValue::String("InstallFinalize".to_string()),
            FieldValue::String("After".to_string()),
        ]),
    );

    Linker::solve_relative_sequences(&mut deferred_db)?;
    let ies = deferred_db.get_records("InstallExecuteSequence");
    crate::check!(ies.iter().any(|r| {
        r.get(0) == Some(&FieldValue::String("PostFinalizeAction".to_string()))
            && r.get(2) == Some(&FieldValue::Short(6601))
    }));
    crate::check!(ies.iter().any(|r| {
        r.get(0) == Some(&FieldValue::String("DeferredAction".to_string()))
            && r.get(2) == Some(&FieldValue::Short(6576))
    }));

    let mut bad_anchor_db = LinkedDatabase::default();
    bad_anchor_db.add_record(
        "_WixSequenceRelative",
        Record::with_fields(vec![
            FieldValue::String("InstallExecuteSequence".to_string()),
            FieldValue::String("OrphanAction".to_string()),
            FieldValue::String("UnknownNonStandardAnchor".to_string()),
            FieldValue::String("Before".to_string()),
        ]),
    );
    crate::check!(matches!(
        Linker::solve_relative_sequences(&mut bad_anchor_db),
        Err(MsiError::WixLinker { ref message }) if message.contains("unresolved sequence anchor")
    ));
    Ok(())
}
