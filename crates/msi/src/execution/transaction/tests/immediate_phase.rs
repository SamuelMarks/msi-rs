//! Phase 1 (Immediate Execution) unit tests: directory resolution, sequence filtering, costing, and script generation.

use super::super::immediate::resolve_directories;
use super::super::{parse_default_dir, parse_file_name, Transaction, WorkerContext, ERROR_SUCCESS};
use super::create_test_database;
use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use crate::execution::costing::DiskCostEngine;
use crate::execution::properties::EvaluationContext;
use crate::package::Package;
use crate::wix::linker::LinkedDatabase;
use std::collections::HashMap;
use std::path::PathBuf;

/// Verifies `parse_default_dir` and `parse_file_name` short/long/source specifications.
#[test]
fn test_parsing_helpers() {
    assert_eq!(parse_default_dir("."), ".");
    assert_eq!(parse_default_dir(""), "");
    assert_eq!(parse_default_dir("MyApp"), "MyApp");
    assert_eq!(
        parse_default_dir("SHORT~1|LongDirectoryName"),
        "LongDirectoryName"
    );
    assert_eq!(
        parse_default_dir("SHORT~1|LongDirectoryName:SRCSHORT~1|SrcLong"),
        "LongDirectoryName"
    );
    assert_eq!(parse_default_dir("target:source"), "target");

    assert_eq!(parse_file_name("app.exe"), "app.exe");
    assert_eq!(
        parse_file_name("APP~1.EXE|Application.exe"),
        "Application.exe"
    );
    assert_eq!(parse_file_name(""), "");
}

/// Verifies `resolve_directories` hierarchy inheritance and `TARGETDIR` property override.
#[test]
fn test_resolve_directories_hierarchy_and_overrides() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    for (id, parent, def) in [
        ("TARGETDIR", None, "SourceDir"),
        (
            "ProgramFiles64Folder",
            Some("TARGETDIR"),
            "PFiles64|Program Files",
        ),
        ("INSTALLFOLDER", Some("ProgramFiles64Folder"), "MyApp"),
        ("SubFolder", Some("INSTALLFOLDER"), "sub:sub_src"),
    ] {
        db.add_record(
            "Directory",
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                parent.map_or(FieldValue::Null, |p| FieldValue::String(p.to_string())),
                FieldValue::String(def.to_string()),
            ]),
        );
    }

    let mut context = EvaluationContext::new();
    context.set_property("TARGETDIR", "/custom/root");
    let resolved = resolve_directories(&db, &mut context)?;

    crate::check_eq!(
        resolved.get("TARGETDIR"),
        Some(&PathBuf::from("/custom/root"))
    );
    let expected_install = PathBuf::from("/custom/root")
        .join("Program Files")
        .join("MyApp");
    crate::check_eq!(resolved.get("INSTALLFOLDER"), Some(&expected_install));
    crate::check_eq!(
        resolved.get("SubFolder"),
        Some(&expected_install.join("sub"))
    );
    crate::check_eq!(
        context.get_property("INSTALLFOLDER"),
        Some(expected_install.to_string_lossy().as_ref())
    );
    Ok(())
}

/// Verifies `resolve_directories` edge cases: parented `TARGETDIR`, empty `sub_name`, orphans, and 17-deep chains.
#[test]
fn test_resolve_directories_edge_cases_and_deep_chains() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    db.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("ProgramFilesFolder".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::String(".".to_string()),
        ]),
    );
    db.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::String("OuterRoot".to_string()),
            FieldValue::Null,
        ]),
    );
    db.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("EmptyParentDir".to_string()),
            FieldValue::String(String::new()),
            FieldValue::String(".".to_string()),
        ]),
    );
    db.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("RootParent".to_string()),
            FieldValue::Null,
            FieldValue::String(".".to_string()),
        ]),
    );
    db.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("ChildDot".to_string()),
            FieldValue::String("RootParent".to_string()),
            FieldValue::String(".".to_string()),
        ]),
    );
    db.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("EmptySubDir".to_string()),
            FieldValue::String("RootParent".to_string()),
            FieldValue::String(":source".to_string()),
        ]),
    );
    db.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("OrphanDir".to_string()),
            FieldValue::String("UnknownParent".to_string()),
            FieldValue::String("orphan_sub".to_string()),
        ]),
    );

    let mut context = EvaluationContext::new();
    let resolved = resolve_directories(&db, &mut context)?;
    for key in [
        "TARGETDIR",
        "RootParent",
        "ChildDot",
        "EmptySubDir",
        "OrphanDir",
    ] {
        crate::check!(resolved.contains_key(key), "missing {key}");
    }

    let mut dir_db_chain = LinkedDatabase::new()?;
    for i in (1..=16).rev() {
        dir_db_chain.add_record(
            "Directory",
            Record::with_fields(vec![
                FieldValue::String(format!("D{i}")),
                FieldValue::String(format!("D{}", i - 1)),
                FieldValue::String(format!("d{i}")),
            ]),
        );
    }
    dir_db_chain.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("D0".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::String("d0".to_string()),
        ]),
    );
    let mut dir_ctx_chain = EvaluationContext::new();
    let chain_resolved = resolve_directories(&dir_db_chain, &mut dir_ctx_chain)?;
    crate::check!(chain_resolved.contains_key("D16"));
    Ok(())
}

/// Verifies `Transaction::prepare` rejects malicious `Directory.DefaultDir` traversal segments.
#[test]
fn test_resolve_directories_rejects_defaultdir_traversal() -> Result<()> {
    let mut bad_dir_db = LinkedDatabase::new()?;
    bad_dir_db.add_record(
        "Directory",
        Record::with_fields(vec![
            FieldValue::String("BAD_DIR".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::String("safe:..|..".to_string()),
        ]),
    );
    let tx_bad = Transaction::new(bad_dir_db, EvaluationContext::new(), DiskCostEngine::new());
    crate::check!(tx_bad.prepare().is_err());
    Ok(())
}

/// Verifies condition filtering, `ALLUSERS=2` UAC/LUA normalization, and `Transaction` context/database accessors.
#[test]
fn test_transaction_condition_filtering_and_allusers_normalization() -> Result<()> {
    let db = create_test_database()?;
    let mut context = EvaluationContext::new();
    context.set_property("INSTALL_MODE", "MINIMAL");

    let mut cost_engine = DiskCostEngine::new();
    cost_engine.register_volume("TARGETDIR", 10_000_000, None);

    let mut tx_init = Transaction::new(db, context, cost_engine);
    crate::check_eq!(
        tx_init.context().get_property("INSTALL_MODE"),
        Some("MINIMAL")
    );
    tx_init.context_mut().set_property("EXTRA_PROP", "1");
    crate::check!(tx_init.database().get_table("File").is_some());

    let tx_prep = tx_init.prepare()?;
    for op in tx_prep.install_script().operations() {
        crate::check_ne!(op.to_string(), "CustomAction(MyCustomAction)");
    }

    std::env::set_var("MSI_TEST_ELEVATED", "1");
    let mut ctx_elev = EvaluationContext::new();
    ctx_elev.set_property("ALLUSERS", "2");
    let tx_elev = Transaction::new(LinkedDatabase::new()?, ctx_elev, DiskCostEngine::new());
    crate::check_eq!(tx_elev.context().get_property("ALLUSERS"), Some("1"));
    std::env::remove_var("MSI_TEST_ELEVATED");

    std::env::set_var("MSI_TEST_ELEVATED", "0");
    let mut ctx_lua = EvaluationContext::new();
    ctx_lua.set_property("ALLUSERS", "2");
    let tx_lua = Transaction::new(LinkedDatabase::new()?, ctx_lua, DiskCostEngine::new());
    crate::check_eq!(tx_lua.context().get_property("ALLUSERS"), Some(""));
    std::env::remove_var("MSI_TEST_ELEVATED");
    Ok(())
}

/// Verifies `Transaction::prepare` handling of `Null`/negative/`Long` sequence rows, null file sizes, and `cost_engine()`.
#[test]
fn test_transaction_generate_scripts_edge_cases() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    let seq_table = "InstallExecuteSequence";
    for (act, seq) in [
        ("CostInitialize", 10i16),
        ("FileCost", 20),
        ("CostFinalize", 30),
        ("CreateFolders", 40),
        ("InstallFiles", 50),
        ("WriteRegistryValues", 60),
        ("CreateShortcuts", 70),
    ] {
        db.add_record(
            seq_table,
            Record::with_fields(vec![
                FieldValue::String(act.to_string()),
                FieldValue::Null,
                FieldValue::Short(seq),
            ]),
        );
    }
    for rec in [
        vec![FieldValue::Null, FieldValue::Null, FieldValue::Short(5)],
        vec![
            FieldValue::String("NullSeqAction".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ],
        vec![
            FieldValue::String("NegativeSeq".to_string()),
            FieldValue::Null,
            FieldValue::Short(-1),
        ],
        vec![
            FieldValue::String("WhitespaceCondAction".to_string()),
            FieldValue::String("   ".to_string()),
            FieldValue::Short(15),
        ],
        vec![
            FieldValue::String("LongSeqAction".to_string()),
            FieldValue::Null,
            FieldValue::Long(150),
        ],
    ] {
        db.add_record(seq_table, Record::with_fields(rec));
    }

    db.add_record("Directory", Record::with_fields(vec![FieldValue::Null]));
    for (fid, fname, fsize) in [
        ("FileNullSize", Some("file_null_size.txt"), FieldValue::Null),
        (
            "FileZeroSize",
            Some("file_zero_size.txt"),
            FieldValue::Long(0),
        ),
        ("FileNullName", None, FieldValue::Long(100)),
    ] {
        db.add_record(
            "File",
            Record::with_fields(vec![
                FieldValue::String(fid.to_string()),
                FieldValue::String("Comp1".to_string()),
                fname.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                fsize,
            ]),
        );
    }
    db.add_record(
        "Registry",
        Record::with_fields(vec![
            FieldValue::String("RegNulls".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    db.add_record(
        "Shortcut",
        Record::with_fields(vec![
            FieldValue::String("ScNullTarget".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::String("ShortCut".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::Null,
        ]),
    );

    let mut context = EvaluationContext::new();
    context.set_property("TARGETDIR", r"C:\TestApp");
    let mut cost_engine = DiskCostEngine::new();
    cost_engine.register_volume("TARGETDIR", 10_000_000, None);

    let tx = Transaction::new(db, context, cost_engine)
        .sequence_table(seq_table)
        .prepare()?;
    crate::check_eq!(tx.install_script().len(), tx.rollback_script().len());
    crate::check!(tx.cost_engine().volumes().next().is_some());
    Ok(())
}

/// Verifies `Media`, `Binary`, `CustomAction` (`Rollback`, `Immediate`, `Deferred`, invalid), and `File`/`Shortcut` matrix.
#[test]
fn test_transaction_prepare_media_binary_and_custom_actions() -> Result<()> {
    let mut db = build_full_matrix_database()?;
    db.add_record(
        "Media",
        Record::with_fields(vec![
            FieldValue::Short(4),
            FieldValue::Short(5),
            FieldValue::Null,
            FieldValue::String(String::new()),
        ]),
    );
    db.add_record(
        "CustomAction",
        Record::with_fields(vec![
            FieldValue::String("DeferredAction".to_string()),
            FieldValue::Short(0x0401),
            FieldValue::String("BinaryTable".to_string()),
            FieldValue::String("EntryFn".to_string()),
        ]),
    );
    db.add_record(
        "CustomSeq",
        Record::with_fields(vec![
            FieldValue::String("DeferredAction".to_string()),
            FieldValue::Null,
            FieldValue::Short(900),
        ]),
    );

    let tx = Transaction::new(db, EvaluationContext::new(), DiskCostEngine::new())
        .sequence_table("CustomSeq")
        .with_cabinet("dummy.cab", vec![]);
    let prepared = tx.prepare()?;
    crate::check!(!prepared.install_script().is_empty());
    crate::check!(!prepared.rollback_script().is_empty());

    let mut worker = WorkerContext::new();
    let mut cab_writer =
        crate::cab::writer::CabinetWriter::new(crate::cab::folder::CompressionType::None);
    cab_writer.add_file("dummy.txt", b"dummy")?;
    let dummy_cab = cab_writer.build()?;
    worker.add_cabinet_bytes("dummy.cab", &dummy_cab)?;

    let mut cab3_writer =
        crate::cab::writer::CabinetWriter::new(crate::cab::folder::CompressionType::None);
    cab3_writer.add_file("fil3", b"fil3_content")?;
    cab3_writer.add_file("unk.txt", b"unk_content")?;
    cab3_writer.add_file("fil_unk_dir", b"unk_content")?;
    let cab3_bytes = cab3_writer.build()?;
    worker.add_cabinet_bytes("media3.cab", &cab3_bytes)?;

    let executed = prepared.execute(&mut worker)?;
    crate::check_eq!(
        worker.evaluation_context().get_property("IMMEDIATE_PROP"),
        Some("ImmediateVal")
    );
    crate::check_eq!(
        worker.get_binary("BinString"),
        Some(b"BinaryContent".as_slice())
    );
    crate::check_eq!(worker.get_binary("BinNull"), Some(&[][..]));
    crate::check_eq!(executed.commit(&mut worker)?.return_code(), ERROR_SUCCESS);
    Ok(())
}

/// Builds the `CustomSeq` database fixture for `test_transaction_prepare_media_binary_and_custom_actions`.
///
/// # Returns
///
/// Populated [`LinkedDatabase`].
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] on database initialization error.
fn build_full_matrix_database() -> Result<LinkedDatabase> {
    let mut db = LinkedDatabase::new()?;
    for (act, seq) in [
        ("CostInitialize", 100),
        ("FileCost", 200),
        ("CostFinalize", 300),
        ("CreateFolders", 400),
        ("InstallFiles", 500),
        ("CreateShortcuts", 600),
        ("RollbackCA", 700),
        ("ImmediateCA", 800),
        ("InvalidTypeCA", 850),
    ] {
        db.add_record(
            "CustomSeq",
            Record::with_fields(vec![
                FieldValue::String(act.to_string()),
                FieldValue::Null,
                FieldValue::Short(seq),
            ]),
        );
    }

    for (did, lseq, cab) in [
        (1i16, FieldValue::Long(500), FieldValue::Null),
        (
            2,
            FieldValue::Null,
            FieldValue::String("media2.cab".to_string()),
        ),
        (
            3,
            FieldValue::Short(15),
            FieldValue::String("media3.cab".to_string()),
        ),
    ] {
        db.add_record(
            "Media",
            Record::with_fields(vec![FieldValue::Short(did), lseq, FieldValue::Null, cab]),
        );
    }

    for ca_fields in [
        vec![
            FieldValue::String("RollbackCA".to_string()),
            FieldValue::Long(0x0501),
            FieldValue::Null,
            FieldValue::Null,
        ],
        vec![
            FieldValue::String("ImmediateCA".to_string()),
            FieldValue::Long(51),
            FieldValue::String("IMMEDIATE_PROP".to_string()),
            FieldValue::String("ImmediateVal".to_string()),
        ],
        vec![
            FieldValue::String("NullTypeCA".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ],
        vec![
            FieldValue::Null,
            FieldValue::Short(1),
            FieldValue::Null,
            FieldValue::Null,
        ],
        vec![
            FieldValue::String("InvalidTypeCA".to_string()),
            FieldValue::Long(0x9999),
            FieldValue::Null,
            FieldValue::Null,
        ],
    ] {
        db.add_record("CustomAction", Record::with_fields(ca_fields));
    }

    db.add_record(
        "Binary",
        Record::with_fields(vec![
            FieldValue::String("BinString".to_string()),
            FieldValue::String("BinaryContent".to_string()),
        ]),
    );
    db.add_record(
        "Binary",
        Record::with_fields(vec![
            FieldValue::String("BinNull".to_string()),
            FieldValue::Null,
        ]),
    );
    db.add_record(
        "Binary",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );

    populate_matrix_files_shortcuts_and_components(&mut db);
    Ok(db)
}

/// Populates `File`, `Shortcut`, and `Component` edge rows onto `db`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`].
fn populate_matrix_files_shortcuts_and_components(db: &mut LinkedDatabase) {
    for file_fields in [
        vec![
            FieldValue::Null,
            FieldValue::String("comp1".to_string()),
            FieldValue::String("skip1.txt".to_string()),
            FieldValue::Long(100),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Long(1),
        ],
        vec![
            FieldValue::String("fil2".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Long(200),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Long(2),
        ],
        vec![
            FieldValue::String("fil3".to_string()),
            FieldValue::Null,
            FieldValue::String("valid.txt".to_string()),
            FieldValue::Long(300),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Long(10),
        ],
        vec![
            FieldValue::String("fil_unk_dir".to_string()),
            FieldValue::String("UnknownDirectory".to_string()),
            FieldValue::String("unk.txt".to_string()),
            FieldValue::Long(500),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(15),
        ],
    ] {
        db.add_record("File", Record::with_fields(file_fields));
    }

    for (sc_id, dir_id, name, target) in [
        ("sc1", None, "MyShortcut", "TargetApp"),
        (
            "sc_known_dir",
            Some("TARGETDIR"),
            "KnownDirShortcut",
            "TargetApp2",
        ),
        (
            "sc_unres_dir",
            Some("UnresolvedFolder"),
            "UnresShortcut",
            "TargetApp3",
        ),
    ] {
        db.add_record(
            "Shortcut",
            Record::with_fields(vec![
                FieldValue::String(sc_id.to_string()),
                dir_id.map_or(FieldValue::Null, |d| FieldValue::String(d.to_string())),
                FieldValue::String(name.to_string()),
                FieldValue::Null,
                FieldValue::String(target.to_string()),
            ]),
        );
    }

    db.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("comp1".to_string()),
            FieldValue::String("{11111111-2222-3333-4444-555555555555}".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
        ]),
    );
    db.add_record(
        "Component",
        Record::with_fields(vec![
            FieldValue::String("comp_null_dir".to_string()),
            FieldValue::String("{22222222-2222-3333-4444-555555555555}".to_string()),
            FieldValue::Null,
        ]),
    );
    populate_matrix_registry_prefixes(db);
}

/// Populates `Registry` rows covering `#`-prefixed MSI value encodings and malformed format brackets.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`].
fn populate_matrix_registry_prefixes(db: &mut LinkedDatabase) {
    for (idx, (rk, rn, rv)) in [
        (r"Software\App", "Escaped", "##literal_hash"),
        (r"Software\App", "Expand", r"#%%SystemRoot%\bin"),
        (r"Software\App", "HexLower", "#x0a0b"),
        (r"Software\App", "HexUpper", "#X0C0D"),
        (r"Software\App", "IntVal", "#42"),
        (r"Software\App", "MultiVal", "alpha[~]beta"),
        (r"Software\App", "MultiUnclosed", "alpha[~]beta[UNCLOSED"),
        (r"Software\[UNCLOSED", "[UNCLOSED_NAME", "[UNCLOSED_VAL"),
    ]
    .into_iter()
    .enumerate()
    {
        db.add_record(
            "Registry",
            Record::with_fields(vec![
                FieldValue::String(format!("reg_edge_{idx}")),
                FieldValue::Short(2),
                FieldValue::String(rk.to_string()),
                FieldValue::String(rn.to_string()),
                FieldValue::String(rv.to_string()),
                FieldValue::String("comp1".to_string()),
            ]),
        );
    }
    db.add_record(
        "CustomSeq",
        Record::with_fields(vec![
            FieldValue::String("WriteRegistryValues".to_string()),
            FieldValue::Null,
            FieldValue::Short(550),
        ]),
    );
}

/// Verifies Phase 1 `prepare()` failures on Type 19 abort, unclosed format brackets, DLL failure, and disk quota exceeded.
#[test]
fn test_transaction_prepare_immediate_failure_modes() -> Result<()> {
    for (ca_name, ca_type, ca_src, ca_target) in [
        ("AbortEmpty", 19i16, "", ""),
        ("AbortMsg", 19, "", "Fatal custom error [ProductCode]"),
        ("AbortUnclosed", 19, "", "[UNCLOSED"),
        ("FailDll", 1, "NoDll", "NoEntry"),
    ] {
        let mut db = LinkedDatabase::new()?;
        db.add_record(
            "CustomAction",
            Record::with_fields(vec![
                FieldValue::String(ca_name.to_string()),
                FieldValue::Short(ca_type),
                FieldValue::String(ca_src.to_string()),
                FieldValue::String(ca_target.to_string()),
            ]),
        );
        db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String(ca_name.to_string()),
                FieldValue::Null,
                FieldValue::Short(10),
            ]),
        );
        let tx = Transaction::new(db, EvaluationContext::new(), DiskCostEngine::new());
        crate::check!(tx.prepare().is_err(), "{ca_name}");
    }

    let mut cost_engine_exceeded = DiskCostEngine::new();
    cost_engine_exceeded.register_volume("TARGETDIR", 1, Some(4096));
    let tx_cost_exceeded = Transaction::new(
        create_test_database()?,
        EvaluationContext::new(),
        cost_engine_exceeded,
    );
    crate::check!(tx_cost_exceeded.prepare().is_err());

    let db = create_test_database()?;
    let mut cab_writer =
        crate::cab::writer::CabinetWriter::new(crate::cab::folder::CompressionType::None);
    cab_writer.add_file("test.bin", b"binary")?;
    let cab_data = cab_writer.build()?;
    let mut cabs_map = HashMap::new();
    cabs_map.insert("#media1.cab".to_string(), cab_data.clone());
    let tx = Transaction::new(db.clone(), EvaluationContext::new(), DiskCostEngine::new())
        .with_cabinet("#test.cab", cab_data)
        .with_cabinets(cabs_map);
    let pkg = Package::new(
        crate::package::PackageMetadata::new(
            "Pkg",
            "Vendor",
            crate::package::ProductVersion::new(1, 0, 0),
            "{12345678-1234-1234-1234-123456789012}",
        ),
        db,
        crate::database::summary_info::SummaryInfo::default(),
        tx.embedded_cabinets,
    );
    let tx_from_pkg =
        Transaction::from_package(&pkg, EvaluationContext::new(), DiskCostEngine::new());
    let mut worker = WorkerContext::new();
    let tx_exec = tx_from_pkg.prepare()?.execute(&mut worker)?;
    crate::check!(worker.has_cabinet("#test.cab"));
    crate::check!(worker.has_cabinet("#media1.cab"));
    crate::check_eq!(tx_exec.commit(&mut worker)?.return_code(), ERROR_SUCCESS);
    Ok(())
}
