//! Exhaustive standard actions matrix unit tests covering `file_ops`, `registry_ops`, and `system_ops`.

use super::super::{ScriptOp, Transaction, WorkerContext, ERROR_SUCCESS};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::execution::costing::DiskCostEngine;
use crate::execution::properties::EvaluationContext;
use crate::wix::linker::LinkedDatabase;

/// Verifies `ProcessComponents`, `RemoveFiles`, `RemoveRegistryValues`, `WriteEnvironmentStrings`, and `ServiceInstall`/`ServiceControl`.
#[test]
fn test_core_component_file_registry_env_and_service_actions() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    populate_component_remove_and_env_tables(&mut db);
    populate_service_install_and_control_tables(&mut db);

    for (act, seq) in [
        ("InstallValidate", 10i16),
        ("InstallInitialize", 20),
        ("ProcessComponents", 30),
        ("StopServices", 40),
        ("DeleteServices", 50),
        ("RemoveFiles", 60),
        ("RemoveRegistryValues", 70),
        ("WriteEnvironmentStrings", 80),
        ("InstallServices", 90),
        ("StartServices", 100),
        ("InstallFinalize", 110),
    ] {
        db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String(act.to_string()),
                FieldValue::Null,
                FieldValue::Short(seq),
            ]),
        );
    }

    let prep = Transaction::new(db, EvaluationContext::new(), DiskCostEngine::new()).prepare()?;
    crate::check!(prep
        .install_script()
        .operations()
        .iter()
        .any(|op| matches!(op, ScriptOp::StopService { .. })));
    crate::check!(prep
        .install_script()
        .operations()
        .iter()
        .any(|op| matches!(op, ScriptOp::DeleteService { .. })));
    crate::check!(prep
        .install_script()
        .operations()
        .iter()
        .any(|op| matches!(op, ScriptOp::InstallService { .. })));

    let mut worker = WorkerContext::new();
    let exec = prep.execute(&mut worker)?;
    crate::check_eq!(exec.commit(&mut worker)?.return_code(), ERROR_SUCCESS);
    Ok(())
}

/// Populates `Component`, `RemoveFile`, `RemoveRegistry`, and `Environment` rows (including edge/null cases) onto `db`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`].
fn populate_component_remove_and_env_tables(db: &mut LinkedDatabase) {
    for fields in [
        vec![
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("{11111111-2222-3333-4444-555555555501}".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Short(0),
            FieldValue::String("1 = 1".to_string()),
            FieldValue::String(r"C:\App\app.exe".to_string()),
        ],
        vec![
            FieldValue::String("CompAbsent".to_string()),
            FieldValue::String("{11111111-2222-3333-4444-555555555502}".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Short(0),
            FieldValue::String("1 = 0".to_string()),
            FieldValue::String(r"C:\App\absent.exe".to_string()),
        ],
        vec![
            FieldValue::String("CompNoKp".to_string()),
            FieldValue::String("{11111111-2222-3333-4444-555555555503}".to_string()),
            FieldValue::Null,
            FieldValue::Short(0),
            FieldValue::String(String::new()),
            FieldValue::Null,
        ],
        vec![
            FieldValue::String("CompNoGuid".to_string()),
            FieldValue::Null,
        ],
        vec![FieldValue::Short(999)],
    ] {
        db.add_record("Component", Record::with_fields(fields));
    }

    for (key, fname, dir) in [
        ("RF1", Some("old.log"), Some("TARGETDIR")),
        ("RF_All", None, Some("TARGETDIR")),
        ("RF_Empty", Some(""), Some("TARGETDIR")),
        ("RF_Unres", Some("temp.txt"), Some("UNRESOLVED_DIR_PROP")),
        ("RF_NoDir", Some("bad.txt"), None),
    ] {
        db.add_record(
            "RemoveFile",
            Record::with_fields(vec![
                FieldValue::String(key.to_string()),
                FieldValue::String("Comp1".to_string()),
                fname.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                dir.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                FieldValue::Short(1),
            ]),
        );
    }
    populate_remove_registry_and_env_tables(db);
}

/// Populates `RemoveRegistry` and `Environment` rows onto `db`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`].
fn populate_remove_registry_and_env_tables(db: &mut LinkedDatabase) {
    for (id, root, key, name) in [
        (
            "RR1",
            Some(2i16),
            Some(r"Software\App\Legacy"),
            Some("OldKey"),
        ),
        (
            "RR_NullName",
            Some(2),
            Some(r"Software\App\LegacyKey"),
            None,
        ),
        ("RR_DefRoot", None, Some(r"Software\App\DefRoot"), None),
        ("RR_NoKey", Some(2), None, None),
    ] {
        db.add_record(
            "RemoveRegistry",
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                root.map_or(FieldValue::Null, FieldValue::Short),
                key.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                name.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                FieldValue::String("Comp1".to_string()),
            ]),
        );
    }
    for (id, name, val) in [
        ("Env1", Some("=APP_DIR"), Some("[TARGETDIR]")),
        ("Env_NoVal", Some("=APP_EMPTY"), None),
        ("Env_NoName", None, None),
    ] {
        db.add_record(
            "Environment",
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                name.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                val.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                FieldValue::String("Comp1".to_string()),
            ]),
        );
    }
}

/// Populates `ServiceInstall` and `ServiceControl` rows (including null-field fallbacks) onto `db`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`].
fn populate_service_install_and_control_tables(db: &mut LinkedDatabase) {
    for fields in [
        vec![
            FieldValue::String("Svc1".to_string()),
            FieldValue::String("AppService".to_string()),
            FieldValue::String("App Display Service".to_string()),
            FieldValue::Long(0x10),
            FieldValue::Long(2),
            FieldValue::Long(1),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("Comp1".to_string()),
        ],
        vec![
            FieldValue::String("SvcDefaults".to_string()),
            FieldValue::String("AppSvcDefaults".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ],
        vec![
            FieldValue::String("SvcNoName".to_string()),
            FieldValue::Null,
        ],
    ] {
        db.add_record("ServiceInstall", Record::with_fields(fields));
    }

    for fields in [
        vec![
            FieldValue::String("SC_Stop".to_string()),
            FieldValue::String("AppService".to_string()),
            FieldValue::Short(0x0002),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("Comp1".to_string()),
        ],
        vec![
            FieldValue::String("SC_Start".to_string()),
            FieldValue::String("AppService".to_string()),
            FieldValue::Short(0x0001),
            FieldValue::String("-run".to_string()),
            FieldValue::Null,
            FieldValue::String("Comp1".to_string()),
        ],
        vec![
            FieldValue::String("SC_StartNoArgs".to_string()),
            FieldValue::String("AppService".to_string()),
            FieldValue::Short(0x0001),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("Comp1".to_string()),
        ],
        vec![
            FieldValue::String("SC_Delete".to_string()),
            FieldValue::String("AppService".to_string()),
            FieldValue::Short(0x0004),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("Comp1".to_string()),
        ],
        vec![
            FieldValue::String("SC_NoEvent".to_string()),
            FieldValue::String("IgnoredSvc".to_string()),
            FieldValue::Null,
        ],
        vec![
            FieldValue::String("SC_StopNoName".to_string()),
            FieldValue::Null,
            FieldValue::Short(0x0002),
        ],
        vec![
            FieldValue::String("SC_DelNoName".to_string()),
            FieldValue::Null,
            FieldValue::Short(0x0004),
        ],
        vec![
            FieldValue::String("SC_StartNoName".to_string()),
            FieldValue::Null,
            FieldValue::Short(0x0001),
        ],
    ] {
        db.add_record("ServiceControl", Record::with_fields(fields));
    }
}

/// Verifies compilation of all remaining standard MSI sequence actions with populated tables.
#[test]
fn test_all_remaining_standard_actions_populated() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    populate_all_standard_action_tables(&mut db);

    let all_actions = [
        "INSTALL",
        "ADMIN",
        "ADVERTISE",
        "ExecuteAction",
        "InstallExecute",
        "InstallExecuteAgain",
        "InstallAdminPackage",
        "AppSearch",
        "CCPSearch",
        "RMCCPSearch",
        "FindRelatedProducts",
        "MigrateFeatureStates",
        "RemoveExistingProducts",
        "LaunchConditions",
        "ValidateProductID",
        "DuplicateFiles",
        "RemoveDuplicateFiles",
        "MoveFiles",
        "PatchFiles",
        "WriteIniValues",
        "RemoveIniValues",
        "RemoveFolders",
        "RemoveShortcuts",
        "RemoveEnvironmentStrings",
        "RegisterClassInfo",
        "UnregisterClassInfo",
        "UnregisterExtensionInfo",
        "UnregisterProgIdInfo",
        "UnregisterMIMEInfo",
        "RegisterTypeLibraries",
        "UnregisterTypeLibraries",
        "SelfRegModules",
        "SelfUnregModules",
        "RegisterComPlus",
        "UnregisterComPlus",
        "MsiPublishAssemblies",
        "MsiUnpublishAssemblies",
        "UnregisterFonts",
        "SetODBCFolders",
        "RemoveODBC",
        "BindImage",
        "IsolateComponents",
        "InstallSFPCatalogFile",
        "PublishComponents",
        "UnpublishComponents",
        "PublishFeatures",
        "UnpublishFeatures",
        "PublishProduct",
        "UnpublishProduct",
        "RegisterProduct",
        "RegisterUser",
        "ResolveSource",
        "AllocateRegistrySpace",
        "DisableRollback",
        "ScheduleReboot",
        "ForceReboot",
    ];
    for (idx, act) in all_actions.iter().enumerate() {
        let seq = i16::try_from(idx.saturating_add(1)).unwrap_or(1);
        db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String((*act).to_string()),
                FieldValue::Null,
                FieldValue::Short(seq),
            ]),
        );
    }

    let mut ctx = EvaluationContext::new();
    ctx.set_property("CCP_SIG", "1");
    ctx.set_property("PIDKEY", "12345-67890");
    let prepared = Transaction::new(db, ctx, DiskCostEngine::new()).prepare()?;
    crate::check!(!prepared.install_script().is_empty());

    let mut fail_lc_db = LinkedDatabase::new()?;
    fail_lc_db.add_record(
        "LaunchCondition",
        Record::with_fields(vec![
            FieldValue::String("0".to_string()),
            FieldValue::String("Must fail".to_string()),
        ]),
    );
    fail_lc_db.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("LaunchConditions".to_string()),
            FieldValue::Null,
            FieldValue::Short(1),
        ]),
    );
    crate::check!(matches!(
        Transaction::new(fail_lc_db, EvaluationContext::new(), DiskCostEngine::new()).prepare(),
        Err(MsiError::LaunchConditionFailed { .. })
    ));
    Ok(())
}

/// Populates standard action tables (`AppSearch`, `Upgrade`, `DuplicateFile`, `IniFile`, COM, Assembly, etc.) onto `db`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`].
fn populate_all_standard_action_tables(db: &mut LinkedDatabase) {
    db.add_record(
        "AppSearch",
        Record::with_fields(vec![
            FieldValue::String("FOUND_DIR".to_string()),
            FieldValue::String("Sig1".to_string()),
        ]),
    );
    db.add_record(
        "CCPSearch",
        Record::with_fields(vec![FieldValue::String("CCP_SIG".to_string())]),
    );
    db.add_record(
        "Upgrade",
        Record::with_fields(vec![
            FieldValue::String("{11111111-1111-1111-1111-111111111111}".to_string()),
            FieldValue::String("1.0.0".to_string()),
            FieldValue::String("2.0.0".to_string()),
            FieldValue::Null,
            FieldValue::Long(1),
            FieldValue::Null,
            FieldValue::String("OLDPRODUCTS".to_string()),
        ]),
    );
    db.add_record(
        "LaunchCondition",
        Record::with_fields(vec![
            FieldValue::String("1".to_string()),
            FieldValue::String("OK".to_string()),
        ]),
    );
    db.add_record(
        "DuplicateFile",
        Record::with_fields(vec![
            FieldValue::String("Dup1".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("File1".to_string()),
            FieldValue::String("dup.exe".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
        ]),
    );
    db.add_record(
        "MoveFile",
        Record::with_fields(vec![
            FieldValue::String("Move1".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("old.txt".to_string()),
            FieldValue::String("new.txt".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Short(1),
        ]),
    );
    db.add_record(
        "Patch",
        Record::with_fields(vec![FieldValue::String("File1".to_string())]),
    );
    db.add_record(
        "IniFile",
        Record::with_fields(vec![
            FieldValue::String("Ini1".to_string()),
            FieldValue::String("app.ini".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::String("Main".to_string()),
            FieldValue::String("Key1".to_string()),
            FieldValue::String("Val1".to_string()),
            FieldValue::Short(0),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    db.add_record(
        "RemoveIniFile",
        Record::with_fields(vec![
            FieldValue::String("RemIni1".to_string()),
            FieldValue::String("app.ini".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::String("Main".to_string()),
            FieldValue::String("Key1".to_string()),
            FieldValue::Null,
            FieldValue::Short(2),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    populate_system_and_publishing_tables(db);
}

/// Populates folder, shortcut, environment, COM, assembly, font, ODBC, and publishing rows onto `db`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`].
fn populate_system_and_publishing_tables(db: &mut LinkedDatabase) {
    db.add_record(
        "CreateFolder",
        Record::with_fields(vec![
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    db.add_record(
        "Shortcut",
        Record::with_fields(vec![
            FieldValue::String("Sc1".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::String("App".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("AppTarget".to_string()),
        ]),
    );
    db.add_record(
        "Environment",
        Record::with_fields(vec![
            FieldValue::String("Env1".to_string()),
            FieldValue::String("=MY_VAR".to_string()),
            FieldValue::String("1".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    db.add_record(
        "Class",
        Record::with_fields(vec![
            FieldValue::String("{22222222-2222-2222-2222-222222222222}".to_string()),
            FieldValue::String("InprocServer32".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    db.add_record(
        "Extension",
        Record::with_fields(vec![
            FieldValue::String("abc".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    db.add_record(
        "ProgId",
        Record::with_fields(vec![FieldValue::String("MyApp.Doc".to_string())]),
    );
    db.add_record(
        "MIME",
        Record::with_fields(vec![
            FieldValue::String("application/x-abc".to_string()),
            FieldValue::String("abc".to_string()),
        ]),
    );
    db.add_record(
        "TypeLib",
        Record::with_fields(vec![FieldValue::String(
            "{33333333-3333-3333-3333-333333333333}".to_string(),
        )]),
    );
    for (tbl, val) in [
        ("SelfReg", "File1"),
        ("ComPlus", "Comp1"),
        ("MsiAssembly", "Comp1"),
        ("BindImage", "File1"),
        ("SFPCatalog", "cat1.cat"),
    ] {
        db.add_record(
            tbl,
            Record::with_fields(vec![FieldValue::String(val.to_string())]),
        );
    }
    for (tbl, k1, k2) in [
        ("Font", "FontFile1", "Arial Custom"),
        ("ODBCDriver", "Drv1", "SQLite3 Driver"),
        ("IsolatedComponent", "SharedComp", "AppComp"),
        (
            "PublishComponent",
            "{44444444-4444-4444-4444-444444444444}",
            "1033",
        ),
    ] {
        db.add_record(
            tbl,
            Record::with_fields(vec![
                FieldValue::String(k1.to_string()),
                FieldValue::String(k2.to_string()),
            ]),
        );
    }
    db.add_record(
        "Feature",
        Record::with_fields(vec![
            FieldValue::String("MainFeature".to_string()),
            FieldValue::Null,
        ]),
    );
}

/// Verifies null-column and default-fallback branches across `file_ops`, `registry_ops`, `system_ops`, and `AppSearch`.
#[test]
fn test_standard_actions_null_and_default_fallback_branches() -> Result<()> {
    let mut edge_db = LinkedDatabase::new()?;
    edge_db.set_property_value("P1", "V1");
    edge_db.set_property_value("P1", "V2");
    let eval_ctx = edge_db.to_evaluation_context();
    crate::check_eq!(eval_ctx.get_property("P1"), Some("V2"));
    edge_db.sync_from_evaluation_context(&eval_ctx);
    edge_db.set_property_value("P1", "");
    crate::check!(edge_db.get_property_value("P1").is_none());

    let ini_tmp = tempfile::NamedTempFile::new()?;
    let nl = char::from(10u8);
    std::fs::write(ini_tmp.path(), format!("[Sec]{nl}Key=FoundVal{nl}"))?;
    populate_edge_fallback_records(&mut edge_db, &ini_tmp.path().to_string_lossy());

    for (idx, act) in [
        "AppSearch",
        "CCPSearch",
        "LaunchConditions",
        "DuplicateFiles",
        "RemoveDuplicateFiles",
        "MoveFiles",
        "WriteIniValues",
        "RemoveIniValues",
        "RemoveEnvironmentStrings",
        "RegisterClassInfo",
        "UnregisterClassInfo",
        "RegisterTypeLibraries",
        "PublishFeatures",
        "UnpublishFeatures",
        "FindRelatedProducts",
        "MigrateFeatureStates",
        "RemoveExistingProducts",
    ]
    .iter()
    .enumerate()
    {
        let seq = i16::try_from(idx.saturating_add(1)).unwrap_or(1);
        edge_db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String((*act).to_string()),
                FieldValue::Null,
                FieldValue::Short(seq),
            ]),
        );
    }
    let edge_prep =
        Transaction::new(edge_db, EvaluationContext::new(), DiskCostEngine::new()).prepare()?;
    crate::check_eq!(
        edge_prep.context().get_property("FOUND_PROP"),
        Some("FoundVal")
    );

    verify_null_row_tables_and_preset_sourcedir()?;
    Ok(())
}

/// Populates partial/null records onto `edge_db` for fallback branch testing.
///
/// # Arguments
///
/// * `edge_db` - Mutable [`LinkedDatabase`].
/// * `ini_path` - Path to temporary INI file for `IniLocator`.
fn populate_edge_fallback_records(edge_db: &mut LinkedDatabase, ini_path: &str) {
    edge_db.add_record(
        "DuplicateFile",
        Record::with_fields(vec![
            FieldValue::String("DupNull".to_string()),
            FieldValue::String("C1".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    edge_db.add_record(
        "DuplicateFile",
        Record::with_fields(vec![
            FieldValue::String("DupDef".to_string()),
            FieldValue::String("C1".to_string()),
            FieldValue::String("F1".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    edge_db.add_record(
        "DuplicateFile",
        Record::with_fields(vec![
            FieldValue::String("DupEmptyName".to_string()),
            FieldValue::String("C1".to_string()),
            FieldValue::String("F1".to_string()),
            FieldValue::String(String::new()),
            FieldValue::Null,
        ]),
    );
    edge_db.add_record(
        "MoveFile",
        Record::with_fields(vec![
            FieldValue::String("MvDef".to_string()),
            FieldValue::String("C1".to_string()),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    edge_db.add_record(
        "IniFile",
        Record::with_fields(vec![
            FieldValue::String("IniNull".to_string()),
            FieldValue::Null,
        ]),
    );
    edge_db.add_record(
        "IniFile",
        Record::with_fields(vec![
            FieldValue::String("IniDef".to_string()),
            FieldValue::String("a.ini".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    edge_db.add_record(
        "RemoveIniFile",
        Record::with_fields(vec![
            FieldValue::String("RemIniNull".to_string()),
            FieldValue::Null,
        ]),
    );
    edge_db.add_record(
        "RemoveIniFile",
        Record::with_fields(vec![
            FieldValue::String("RemIniDef".to_string()),
            FieldValue::String("a.ini".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    edge_db.add_record(
        "Environment",
        Record::with_fields(vec![FieldValue::String("E1".to_string()), FieldValue::Null]),
    );
    edge_db.add_record("Class", Record::with_fields(vec![FieldValue::Null]));
    edge_db.add_record(
        "Class",
        Record::with_fields(vec![
            FieldValue::String("{11111111-1111-1111-1111-111111111111}".to_string()),
            FieldValue::Null,
        ]),
    );
    populate_edge_locator_and_upgrade_records(edge_db, ini_path);
}

/// Populates `AppSearch`, `IniLocator`, `LaunchCondition`, `Feature`, and `Upgrade` edge rows onto `edge_db`.
///
/// # Arguments
///
/// * `edge_db` - Mutable [`LinkedDatabase`].
/// * `ini_path` - Path to temporary INI file for `IniLocator`.
fn populate_edge_locator_and_upgrade_records(edge_db: &mut LinkedDatabase, ini_path: &str) {
    edge_db.add_record(
        "AppSearch",
        Record::with_fields(vec![
            FieldValue::String("FOUND_PROP".to_string()),
            FieldValue::String("IniSig".to_string()),
        ]),
    );
    edge_db.add_record(
        "IniLocator",
        Record::with_fields(vec![
            FieldValue::String("IniSig".to_string()),
            FieldValue::String(ini_path.to_string()),
            FieldValue::String("Sec".to_string()),
            FieldValue::String("Key".to_string()),
            FieldValue::Short(0),
            FieldValue::Short(2),
        ]),
    );
    for tbl in [
        "CCPSearch",
        "LaunchCondition",
        "Feature",
        "TypeLib",
        "Upgrade",
    ] {
        edge_db.add_record(tbl, Record::with_fields(vec![FieldValue::Null]));
    }
    edge_db.add_record(
        "CCPSearch",
        Record::with_fields(vec![FieldValue::String("IniSig".to_string())]),
    );
    edge_db.add_record(
        "LaunchCondition",
        Record::with_fields(vec![FieldValue::String("1".to_string()), FieldValue::Null]),
    );
    edge_db.add_record(
        "Feature",
        Record::with_fields(vec![
            FieldValue::String("ChildFeat".to_string()),
            FieldValue::String("ParentFeat".to_string()),
        ]),
    );
    edge_db.add_record(
        "Feature",
        Record::with_fields(vec![
            FieldValue::String("RootFeat".to_string()),
            FieldValue::Null,
        ]),
    );
    edge_db.add_record(
        "Upgrade",
        Record::with_fields(vec![
            FieldValue::String("{22222222-2222-2222-2222-222222222222}".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(1),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    edge_db.add_record(
        "Upgrade",
        Record::with_fields(vec![
            FieldValue::String("{33333333-3333-3333-3333-333333333333}".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("UPG_PROP".to_string()),
        ]),
    );
}

/// Verifies null-key rows across remaining standard tables and pre-populated `SourceDir` preservation.
///
/// # Returns
///
/// `Ok(())` when `prepare()` skips null rows cleanly and preserves `SourceDir`.
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] if `prepare()` unexpectedly fails.
fn verify_null_row_tables_and_preset_sourcedir() -> Result<()> {
    let mut null_db = LinkedDatabase::default();
    for tbl in [
        "Patch",
        "CreateFolder",
        "Extension",
        "ProgId",
        "MIME",
        "PublishComponent",
        "SelfReg",
        "ComPlus",
        "BindImage",
        "SFPCatalog",
        "IsolatedComponent",
        "ODBCDriver",
    ] {
        null_db.add_record(
            tbl,
            Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
        );
    }
    null_db.add_record("Shortcut", Record::with_fields(vec![FieldValue::Null; 5]));

    for (idx, act) in [
        "CCPSearch",
        "PatchFiles",
        "RemoveFolders",
        "RemoveShortcuts",
        "IsolateComponents",
        "UnregisterExtensionInfo",
        "UnregisterProgIdInfo",
        "UnregisterMIMEInfo",
        "PublishComponents",
        "UnpublishComponents",
        "RemoveODBC",
        "SelfRegModules",
        "RegisterComPlus",
        "BindImage",
        "InstallSFPCatalogFile",
        "ResolveSource",
    ]
    .iter()
    .enumerate()
    {
        let seq = i16::try_from(idx.saturating_add(1)).unwrap_or(1);
        null_db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String((*act).to_string()),
                FieldValue::Null,
                FieldValue::Short(seq),
            ]),
        );
    }

    let mut preset_ctx = EvaluationContext::new();
    preset_ctx.set_property("SourceDir", r"D:\InstallSource");
    let prepared = Transaction::new(null_db, preset_ctx, DiskCostEngine::new()).prepare()?;
    crate::check_eq!(
        prepared.context().get_property("SourceDir"),
        Some(r"D:\InstallSource")
    );
    Ok(())
}
