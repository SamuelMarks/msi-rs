//! Unit tests for COM registration tables, ODBC/Font actions, registry `-1` root resolution, and WIM extraction.

use super::super::{RollbackOp, ScriptOp, Transaction, WorkerContext};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use crate::execution::costing::DiskCostEngine;
use crate::execution::properties::EvaluationContext;
use crate::execution::script::{InstallScript, RollbackScript};
use crate::wix::linker::LinkedDatabase;
use std::fs;

/// Verifies `ODBCDriver`, `ODBCDataSource`, and `Font` script compilation (including null rows) and worker execution.
#[test]
fn test_odbc_and_font_script_generation_and_worker_execution() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    for (id, drv) in [("id1", Some("Driver1")), ("id1_null", None)] {
        db.add_record(
            "ODBCDriver",
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                drv.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            ]),
        );
    }
    for (id, ds) in [("id2", Some("DS1")), ("id2_null", None)] {
        db.add_record(
            "ODBCDataSource",
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                ds.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            ]),
        );
    }
    for (fid, title) in [
        (Some("file_id"), Some("Title1")),
        (Some("unmapped_font_file"), Some("TitleUnmapped")),
        (Some("file_id_null"), None),
        (None, Some("Title2")),
    ] {
        db.add_record(
            "Font",
            Record::with_fields(vec![
                fid.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                title.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            ]),
        );
    }
    for (seq, act) in [(100i16, "InstallODBC"), (101, "RegisterFonts")] {
        db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String(act.to_string()),
                FieldValue::String("1".to_string()),
                FieldValue::Short(seq),
            ]),
        );
    }

    let mut ctx = EvaluationContext::new();
    ctx.set_property("file_id", r"C:\Fonts\font.ttf");
    let prepared = Transaction::new(db, ctx, DiskCostEngine::default()).prepare()?;

    let iscript = prepared.install_script().operations();
    let rscript = prepared.rollback_script().operations();
    for expected in [
        "@@InstallODBCDriver",
        "@@InstallODBCDataSource",
        "@@RegisterFont",
    ] {
        crate::check!(iscript
            .iter()
            .any(|op| matches!(op, ScriptOp::CustomAction { action, .. } if action == expected)));
    }
    for expected_rb in [
        "@@UninstallODBCDriver",
        "@@UninstallODBCDataSource",
        "@@UnregisterFont",
    ] {
        crate::check!(rscript.iter().any(
            |op| matches!(op, RollbackOp::RollbackCustomAction { action, .. } if action == expected_rb)
        ));
    }

    let mut worker = WorkerContext::new();
    let mut direct_is = InstallScript::new();
    direct_is.push(ScriptOp::InstallODBCDriver {
        driver_name: "test".to_string(),
    });
    direct_is.push(ScriptOp::InstallODBCDataSource {
        name: "test".to_string(),
    });
    direct_is.push(ScriptOp::RegisterFont {
        font_title: "test".to_string(),
        file_path: "test".to_string(),
    });
    worker.execute_script(&direct_is)?;
    crate::check!(worker.has_executed_action("InstallODBCDriver(test)"));
    crate::check!(worker.has_executed_action("InstallODBCDataSource(test)"));
    crate::check!(worker.has_executed_action("RegisterFont(test)"));

    let mut direct_rb = RollbackScript::default();
    direct_rb.push(RollbackOp::UninstallODBCDriver {
        driver_name: "test".to_string(),
    });
    direct_rb.push(RollbackOp::UninstallODBCDataSource {
        name: "test".to_string(),
    });
    direct_rb.push(RollbackOp::UnregisterFont {
        font_title: "test".to_string(),
        file_path: "test".to_string(),
    });
    worker.execute_rollback(&direct_rb)?;
    crate::check!(worker.has_executed_action("UninstallODBCDriver(test)"));
    crate::check!(worker.has_executed_action("UninstallODBCDataSource(test)"));
    crate::check!(worker.has_executed_action("UnregisterFont(test)"));
    Ok(())
}

/// Verifies `ProgId`, `Extension`, `Verb`, and `MIME` registration actions across valid, null, and malformed format strings.
#[test]
fn test_com_registration_tables_valid_null_and_malformed_formats() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    populate_com_registration_records(&mut db);
    for (seq, action) in [
        (100i16, "RegisterProgIdInfo"),
        (101, "RegisterExtensionInfo"),
        (102, "RegisterMIMEInfo"),
    ] {
        db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String(action.to_string()),
                FieldValue::String("1".to_string()),
                FieldValue::Short(seq),
            ]),
        );
    }

    let prepared =
        Transaction::new(db, EvaluationContext::new(), DiskCostEngine::new()).prepare()?;
    let ops = prepared.install_script().operations();
    crate::check!(ops.iter().any(
        |op| matches!(op, ScriptOp::WriteRegistry { key, .. } if key.contains("Test.ProgId.1"))
    ));
    crate::check!(ops
        .iter()
        .any(|op| matches!(op, ScriptOp::WriteRegistry { key, .. } if key.contains(".tst"))));
    crate::check!(ops
        .iter()
        .any(|op| matches!(op, ScriptOp::WriteRegistry { key, .. } if key.contains("MIME"))));

    let mut bad_fmt_db = LinkedDatabase::new()?;
    for (seq, action) in [
        (1000i16, "RegisterProgIdInfo"),
        (1010, "RegisterExtensionInfo"),
        (1020, "RegisterMIMEInfo"),
    ] {
        bad_fmt_db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String(action.to_string()),
                FieldValue::Null,
                FieldValue::Short(seq),
            ]),
        );
    }
    bad_fmt_db.add_record(
        "ProgId",
        Record::with_fields(vec![
            FieldValue::String("Bad.ProgId".to_string()),
            FieldValue::Null,
            FieldValue::String("[InvalidFormat".to_string()),
            FieldValue::String("[InvalidFormat".to_string()),
        ]),
    );
    bad_fmt_db.add_record(
        "Extension",
        Record::with_fields(vec![
            FieldValue::String("badext".to_string()),
            FieldValue::Null,
            FieldValue::String("Bad.ProgId".to_string()),
        ]),
    );
    bad_fmt_db.add_record(
        "Verb",
        Record::with_fields(vec![
            FieldValue::String("badext".to_string()),
            FieldValue::String("[InvalidFormat".to_string()),
            FieldValue::Null,
            FieldValue::String("[InvalidFormat".to_string()),
            FieldValue::String("[InvalidFormat".to_string()),
        ]),
    );
    bad_fmt_db.add_record(
        "MIME",
        Record::with_fields(vec![
            FieldValue::String("[InvalidFormat".to_string()),
            FieldValue::String("badext".to_string()),
            FieldValue::String("[InvalidFormat".to_string()),
        ]),
    );
    let bad_prep =
        Transaction::new(bad_fmt_db, EvaluationContext::new(), DiskCostEngine::new()).prepare()?;
    crate::check!(!bad_prep.install_script().is_empty());
    Ok(())
}

/// Populates `ProgId`, `Extension`, `Verb`, and `MIME` rows (including partial/null variants) onto `db`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] receiving COM registration rows.
fn populate_com_registration_records(db: &mut LinkedDatabase) {
    db.add_record(
        "ProgId",
        Record::with_fields(vec![
            FieldValue::String("Test.ProgId.1".to_string()),
            FieldValue::String(String::new()),
            FieldValue::String("{00000000-0000-0000-0000-000000000000}".to_string()),
            FieldValue::String("Test ProgId Description".to_string()),
            FieldValue::String("Icon.exe".to_string()),
            FieldValue::Short(0),
        ]),
    );
    db.add_record("ProgId", Record::with_fields(vec![FieldValue::Null; 6]));
    db.add_record(
        "ProgId",
        Record::with_fields(vec![
            FieldValue::String("Test.ProgId.2".to_string()),
            FieldValue::String(String::new()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    db.add_record(
        "Extension",
        Record::with_fields(vec![
            FieldValue::String("tst".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("Test.ProgId.1".to_string()),
            FieldValue::String("application/test".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    db.add_record(
        "Extension",
        Record::with_fields(vec![
            FieldValue::String("tst2".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    db.add_record("Extension", Record::with_fields(vec![FieldValue::Null; 5]));

    for (verb, cmd, arg) in [
        (Some("open"), Some("mycmd"), Some("%1")),
        (Some("print"), Some("printcmd"), None),
        (Some("edit"), None, None),
        (None, None, None),
    ] {
        db.add_record(
            "Verb",
            Record::with_fields(vec![
                FieldValue::String("tst".to_string()),
                verb.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                FieldValue::Short(0),
                cmd.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                arg.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            ]),
        );
    }
    db.add_record(
        "Verb",
        Record::with_fields(vec![
            FieldValue::String("other_ext".to_string()),
            FieldValue::String("open".to_string()),
            FieldValue::Short(0),
            FieldValue::String("cmd".to_string()),
            FieldValue::Null,
        ]),
    );

    db.add_record(
        "MIME",
        Record::with_fields(vec![
            FieldValue::String("application/test".to_string()),
            FieldValue::String("tst".to_string()),
            FieldValue::String("{00000000-0000-0000-0000-000000000000}".to_string()),
        ]),
    );
    db.add_record("MIME", Record::with_fields(vec![FieldValue::Null; 3]));
    db.add_record(
        "MIME",
        Record::with_fields(vec![
            FieldValue::String("application/null-ext".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
}

/// Verifies `Root = -1` registry key resolution under per-user (`ALLUSERS` unset) vs per-machine (`ALLUSERS=1`).
#[test]
fn test_registry_dynamic_root_minus_one_and_wim_extraction() -> Result<()> {
    let mut db = LinkedDatabase::new()?;
    db.add_record(
        "Registry",
        Record::with_fields(vec![
            FieldValue::String("Reg1".to_string()),
            FieldValue::Short(-1),
            FieldValue::String(r"Software\Test".to_string()),
            FieldValue::String("Val".to_string()),
            FieldValue::String("1".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    db.add_record(
        "RemoveRegistry",
        Record::with_fields(vec![
            FieldValue::String("RemReg1".to_string()),
            FieldValue::Short(-1),
            FieldValue::String(r"Software\Test".to_string()),
            FieldValue::String("Val".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    for (seq, act) in [
        (100i16, "WriteRegistryValues"),
        (101, "RemoveRegistryValues"),
    ] {
        db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String(act.to_string()),
                FieldValue::String("1".to_string()),
                FieldValue::Short(seq),
            ]),
        );
    }

    let prep_user =
        Transaction::new(db.clone(), EvaluationContext::new(), DiskCostEngine::new()).prepare()?;
    crate::check!(prep_user
        .install_script()
        .operations()
        .iter()
        .any(|op| matches!(op, ScriptOp::WriteRegistry { root: 1, .. })));

    let mut machine_ctx = EvaluationContext::new();
    machine_ctx.set_property("ALLUSERS", "1");
    let prep_machine = Transaction::new(db, machine_ctx, DiskCostEngine::new()).prepare()?;
    crate::check!(prep_machine
        .install_script()
        .operations()
        .iter()
        .any(|op| matches!(op, ScriptOp::WriteRegistry { root: 2, .. })));

    let mut vfs_worker = WorkerContext::new();
    let mut vfs_script = InstallScript::new();
    vfs_script.push(ScriptOp::ExtractWimFile {
        wim_source: "src.wim".to_string(),
        image_index: 1,
        wim_path: "sys32/cmd.exe".to_string(),
        destination: "C:/tmp/cmd.exe".to_string(),
    });
    vfs_worker.execute_script(&vfs_script)?;
    crate::check!(vfs_worker.get_file_content("C:/tmp/cmd.exe").is_some());

    let temp_dir = std::env::temp_dir().join(format!("msi_tx_wim_live_{}", std::process::id()));
    if temp_dir.exists() {
        fs::remove_dir_all(&temp_dir)?;
    }
    fs::create_dir_all(&temp_dir)?;
    let dest1 = temp_dir.join("cmd.exe");
    let dest2 = temp_dir.join("data.txt");

    let live_exec =
        crate::execution::worker::executor::LiveWorkerExecutor::new(&temp_dir, "wim_session");
    let mut live_worker = WorkerContext::new().with_live_executor(live_exec);
    let mut live_script = InstallScript::new();
    live_script.push(ScriptOp::ExtractWimFile {
        wim_source: "src.wim".to_string(),
        image_index: 1,
        wim_path: "sys32/cmd.exe".to_string(),
        destination: dest1.to_string_lossy().into_owned(),
    });
    live_script.push(ScriptOp::ExtractWimFile {
        wim_source: "src.wim".to_string(),
        image_index: 1,
        wim_path: "data/data.txt".to_string(),
        destination: dest2.to_string_lossy().into_owned(),
    });
    live_worker.execute_script(&live_script)?;
    crate::check!(dest1.exists() && dest2.exists());
    fs::remove_dir_all(&temp_dir)?;
    Ok(())
}
