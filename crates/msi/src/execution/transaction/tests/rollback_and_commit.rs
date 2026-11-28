//! Phase 3 (Commit & Rollback) unit tests: quarantine restoration, rollback unwinding, and shared ref-counts.

use super::super::{
    RollbackOp, ScriptOp, Transaction, WorkerContext, ERROR_INSTALL_FAILURE, ERROR_SUCCESS,
};
use super::create_test_database;
use crate::error::{MsiError, Result};
use crate::execution::costing::DiskCostEngine;
use crate::execution::properties::EvaluationContext;
use crate::execution::script::{InstallScript, RollbackScript};
use std::fs;

/// Verifies full two-phase transaction success+commit, automatic rollback on failure, and explicit rollback.
#[test]
fn test_transaction_commit_and_rollback_lifecycles() -> Result<()> {
    let db = create_test_database()?;
    let mut context = EvaluationContext::new();
    context.set_property("INSTALL_MODE", "FULL");
    let mut cost_engine = DiskCostEngine::new();
    cost_engine.register_volume("TARGETDIR", 10_000_000, Some(4096));

    let tx_prep = Transaction::new(db.clone(), context.clone(), cost_engine.clone()).prepare()?;
    let mut worker = WorkerContext::new();
    let tx_exec = tx_prep.execute(&mut worker)?;
    crate::check!(worker.has_directory(r"C:\AppDir"));
    crate::check!(worker
        .get_file_content(r"C:\Program Files\App\app.exe")
        .is_some());
    crate::check_eq!(
        worker.get_registry_value(2, r"Software\MyApp", Some("Version")),
        Some(&Some("1.0.0".to_string()))
    );
    crate::check!(worker.has_shortcut(r"C:\Users\Public\Desktop\AppLnk.lnk"));
    let tx_commit = tx_exec.commit(&mut worker)?;
    crate::check_eq!(tx_commit.return_code(), ERROR_SUCCESS);
    crate::check_eq!(worker.quarantine_count(), 0);

    let tx_prep_fail = Transaction::new(db.clone(), context, cost_engine.clone()).prepare()?;
    let mut worker_fail = WorkerContext::new();
    worker_fail.pre_seed_file(r"C:\Program Files\App\app.exe", b"ORIGINAL_PAYLOAD");
    worker_fail.pre_seed_registry(
        2,
        r"Software\MyApp",
        Some("Version".to_string()),
        Some("0.9.0".to_string()),
    );
    worker_fail.simulate_failure_at("MyCustomAction");

    let res = tx_prep_fail.execute(&mut worker_fail);
    crate::check_eq!(
        res.err(),
        Some(MsiError::ExecutionFailed {
            return_code: ERROR_INSTALL_FAILURE,
            action: "MyCustomAction".to_string(),
            message: "Simulated failure at action 'MyCustomAction'".to_string(),
        })
    );
    crate::check_eq!(
        worker_fail.get_file_content(r"C:\Program Files\App\app.exe"),
        Some(b"ORIGINAL_PAYLOAD".as_slice())
    );
    crate::check!(!worker_fail.has_directory(r"C:\AppDir"));
    crate::check!(!worker_fail.has_shortcut(r"C:\Users\Public\Desktop\AppLnk.lnk"));
    crate::check_eq!(worker_fail.quarantine_count(), 0);

    let ctx_plain = EvaluationContext::new();
    let tx_rb1 = Transaction::new(db.clone(), ctx_plain.clone(), cost_engine.clone())
        .sequence_table("InstallExecuteSequence")
        .prepare()?
        .rollback(&mut worker)?;
    crate::check_eq!(tx_rb1.return_code(), ERROR_INSTALL_FAILURE);

    let tx_rb2 = Transaction::new(db, ctx_plain, cost_engine)
        .prepare()?
        .execute(&mut worker)?
        .rollback(&mut worker)?;
    crate::check_eq!(tx_rb2.return_code(), ERROR_INSTALL_FAILURE);
    Ok(())
}

/// Verifies `LiveWorkerExecutor` physical atomic writes, quarantine restoration, commit purge, and `BareMetalRollbackJournal`.
#[test]
fn test_live_executor_and_bare_metal_commit_and_rollback() -> Result<()> {
    let temp_root = std::env::temp_dir().join(format!("msi_tx_live_rb_{}", std::process::id()));
    if temp_root.exists() {
        fs::remove_dir_all(&temp_root)?;
    }
    let target_dir = temp_root.join("target");
    let quarantine_dir = temp_root.join("quarantine");
    fs::create_dir_all(&target_dir)?;

    let existing_path = target_dir.join("app.conf");
    fs::write(&existing_path, b"ORIGINAL_CONFIG")?;
    let new_file_path = target_dir.join("sub").join("binary.bin");

    let exec = crate::execution::LiveWorkerExecutor::new(&quarantine_dir, "test_tx_01");
    let mut worker = WorkerContext::new();
    worker.set_live_executor(exec);
    crate::check!(worker.live_executor().is_some());

    let mut script = InstallScript::new();
    script.push(ScriptOp::CreateFolder {
        path: target_dir.join("sub").to_string_lossy().to_string(),
    });
    script.push(ScriptOp::WriteFile {
        destination: existing_path.to_string_lossy().to_string(),
        content: b"OVERWRITTEN_CONFIG".to_vec(),
    });
    script.push(ScriptOp::WriteFile {
        destination: new_file_path.to_string_lossy().to_string(),
        content: b"NEW_BINARY_PAYLOAD".to_vec(),
    });

    worker.execute_script(&script)?;
    crate::check_eq!(fs::read(&existing_path)?, b"OVERWRITTEN_CONFIG");
    crate::check_eq!(fs::read(&new_file_path)?, b"NEW_BINARY_PAYLOAD");

    let mut rb = RollbackScript::new();
    rb.push(RollbackOp::RestoreRegistry {
        root: 2,
        key: r"Software\DeleteKey".to_string(),
        name: Some("Val".to_string()),
        previous_value: Some("RestoredVal".to_string()),
        existed: true,
    });
    rb.push(RollbackOp::RollbackCustomAction {
        action: "RollbackCA".to_string(),
        action_type: 51,
        source: "TARGET_PROP".to_string(),
        target: "OriginalValue".to_string(),
    });
    rb.push(RollbackOp::RollbackCustomAction {
        action: "BadRollbackCA".to_string(),
        action_type: 0xFFFF,
        source: "TARGET_PROP".to_string(),
        target: "Val".to_string(),
    });
    worker.execute_rollback(&rb)?;
    crate::check_eq!(fs::read(&existing_path)?, b"ORIGINAL_CONFIG");
    crate::check!(!new_file_path.exists());
    crate::check_eq!(
        worker.evaluation_context().get_property("TARGET_PROP"),
        Some("OriginalValue")
    );

    let exec_commit = crate::execution::LiveWorkerExecutor::new(&quarantine_dir, "test_tx_02");
    let mut worker_commit = WorkerContext::new().with_live_executor(exec_commit);
    worker_commit.execute_script(&script)?;
    worker_commit.commit()?;
    crate::check_eq!(fs::read(&existing_path)?, b"OVERWRITTEN_CONFIG");
    crate::check!(!quarantine_dir.exists());

    let bm_file = target_dir.join("bm_created.bin");
    fs::write(&bm_file, b"BM_DATA")?;
    let mut bm_journal = crate::execution::bare_metal::BareMetalRollbackJournal::new();
    bm_journal.record_file(&bm_file);
    let mut worker_bm = WorkerContext::new().with_bare_metal_journal(bm_journal);
    crate::check!(worker_bm.bare_metal_journal_mut().is_some());
    worker_bm.execute_rollback(&RollbackScript::new())?;
    crate::check!(!bm_file.exists());

    fs::remove_dir_all(&temp_root)?;
    Ok(())
}

/// Verifies rollback and commit error propagation when bare-metal or quarantine filesystem operations fail.
#[test]
#[cfg(unix)]
fn test_bare_metal_rollback_and_quarantine_commit_failures() -> Result<()> {
    use super::super::{Executed, Prepared};
    use crate::wix::linker::LinkedDatabase;
    use std::collections::HashMap;
    use std::marker::PhantomData;

    let temp_ro_disk = std::env::temp_dir().join(format!("ro_disk_{}", std::process::id()));
    if temp_ro_disk.exists() {
        fs::remove_dir_all(&temp_ro_disk)?;
    }
    fs::create_dir_all(&temp_ro_disk)?;

    let make_bm_worker = || {
        let mut bm = crate::execution::bare_metal::BareMetalRollbackJournal::new();
        bm.record_partition_wipe(
            crate::platform::disk::BlockDevicePath::new(&temp_ro_disk),
            0,
            10,
        );
        WorkerContext::new().with_bare_metal_journal(bm)
    };

    crate::check!(make_bm_worker()
        .execute_rollback(&RollbackScript::new())
        .is_err());

    let tx_bm_prep = Transaction {
        database: LinkedDatabase::new()?,
        context: EvaluationContext::new(),
        cost_engine: DiskCostEngine::new(),
        install_script: InstallScript::new(),
        rollback_script: RollbackScript::new(),
        sequence_table: "InstallExecuteSequence".to_string(),
        embedded_cabinets: HashMap::new(),
        _state: PhantomData::<Prepared>,
    };
    crate::check!(tx_bm_prep.rollback(&mut make_bm_worker()).is_err());

    let tx_bm_exec = Transaction {
        database: LinkedDatabase::new()?,
        context: EvaluationContext::new(),
        cost_engine: DiskCostEngine::new(),
        install_script: InstallScript::new(),
        rollback_script: RollbackScript::new(),
        sequence_table: "InstallExecuteSequence".to_string(),
        embedded_cabinets: HashMap::new(),
        _state: PhantomData::<Executed>,
    };
    crate::check!(tx_bm_exec.rollback(&mut make_bm_worker()).is_err());
    fs::remove_dir_all(&temp_ro_disk)?;

    let temp_quarantine_file =
        std::env::temp_dir().join(format!("msi_tx_quar_fail_{}", std::process::id()));
    if temp_quarantine_file.exists() {
        fs::remove_file(&temp_quarantine_file)?;
    }
    fs::write(&temp_quarantine_file, b"not_a_directory")?;
    let live_exec =
        crate::execution::worker::LiveWorkerExecutor::new(&temp_quarantine_file, "session_test");
    let mut worker_commit_fail = WorkerContext::new().with_live_executor(live_exec);
    crate::check!(worker_commit_fail.commit().is_err());

    let tx_commit_fail = Transaction {
        database: LinkedDatabase::new()?,
        context: EvaluationContext::new(),
        cost_engine: DiskCostEngine::new(),
        install_script: InstallScript::new(),
        rollback_script: RollbackScript::new(),
        sequence_table: "InstallExecuteSequence".to_string(),
        embedded_cabinets: HashMap::new(),
        _state: PhantomData::<Executed>,
    };
    crate::check!(tx_commit_fail.commit(&mut worker_commit_fail).is_err());
    fs::remove_file(&temp_quarantine_file)?;
    Ok(())
}

/// Verifies `SharedDLLs` reference counting, component client `ProductCode` tracking, and guarded service teardown.
#[test]
fn test_shared_component_and_client_reference_counting() {
    let mut worker = WorkerContext::default();
    let shared_binary = r"C:\Program Files\LibScript\bin\mysqld.exe";
    let service_name = "LibScript_MySQL";

    assert_eq!(worker.get_shared_dll_ref(shared_binary), 0);
    worker.install_component_file(shared_binary, b"mysql_binary_bytes".to_vec(), true);
    worker.register_service(service_name);
    worker.start_service(service_name);
    worker.install_component_file(shared_binary, b"mysql_binary_bytes".to_vec(), true);
    assert_eq!(worker.get_shared_dll_ref(shared_binary), 2);

    assert!(!worker.uninstall_component_file(shared_binary, true));
    assert!(!worker.uninstall_service_guarded(service_name, Some(shared_binary)));
    assert!(worker.uninstall_component_file(shared_binary, true));
    assert!(worker.uninstall_service_guarded(service_name, Some(shared_binary)));
    assert!(!worker.has_service(service_name));

    worker.install_component_file("standalone.txt", b"plain".to_vec(), false);
    assert!(worker.uninstall_component_file("standalone.txt", false));
    assert!(worker.uninstall_service_guarded("StandaloneSvc", None));

    let comp_guid = "{5B2783B0-9A1F-4348-9F93-87CE43C21001}";
    let prod_a = "{E0F45901-83B4-4B21-9B5A-01D38FE81001}";
    let prod_b = "{E0F45901-83B4-4B21-9B5A-01D38FE81002}";
    assert_eq!(worker.get_component_client_count(comp_guid), 0);
    assert_eq!(worker.get_component_clients(comp_guid).len(), 0);

    worker.install_component(
        comp_guid,
        prod_a,
        shared_binary,
        b"B".to_vec(),
        true,
        Some(service_name),
    );
    worker.associate_component_service(comp_guid, service_name);
    worker.install_component(
        comp_guid,
        prod_b,
        shared_binary,
        b"B".to_vec(),
        true,
        Some(service_name),
    );
    assert_eq!(worker.get_component_client_count(comp_guid), 2);
    assert_eq!(worker.get_component_clients(comp_guid).len(), 2);

    worker.install_component(
        "COMP_NO_SVC",
        "{333}",
        "/no_svc.bin",
        b"D".to_vec(),
        true,
        None,
    );
    worker.install_component(
        "COMP_UNSHARED",
        "{555}",
        "/unshared.bin",
        b"D".to_vec(),
        false,
        None,
    );
    worker.register_component_client("COMP_NO_KP", "{444}", None);
    assert!(worker.uninstall_component_guarded("COMP_NO_KP", "{444}"));

    assert!(!worker.uninstall_component_guarded(comp_guid, prod_a));
    assert!(worker.uninstall_component_guarded(comp_guid, prod_b));
    assert_eq!(worker.get_component_client_count(comp_guid), 0);
    assert_eq!(
        worker.unregister_component_client("NON_EXISTENT", "PROD"),
        0
    );
    assert_eq!(worker.increment_shared_dll_ref(r"C:\Shared\x.dll"), 1);
    assert_eq!(worker.decrement_shared_dll_ref(r"C:\Shared\x.dll"), 0);
}
