//! Phase 2 (Deferred Execution) unit tests: worker `.ibs` dispatch, cabinets, live permissions, and custom actions.

use super::super::deferred::is_executable_file;
use super::super::{RollbackOp, ScriptOp, WorkerContext, WorkerIpcMessage};
use crate::error::Result;
use crate::execution::properties::EvaluationContext;
use crate::execution::script::{InstallScript, RollbackScript};
use std::fs;

/// Mock native DLL entry point returning `0` (`ERROR_SUCCESS`).
///
/// # Arguments
///
/// * `_h` - Unused MSI session handle.
///
/// # Returns
///
/// `0` (`ERROR_SUCCESS`).
///
/// # Safety
///
/// Safe C-ABI callback that does not dereference pointers.
const unsafe extern "system-unwind" fn mock_entry_fn(
    _h: crate::execution::handles::RawMsiHandle,
) -> u32 {
    0
}

/// Verifies `is_executable_file` and `WorkerIpcMessage` variants.
#[test]
fn test_executable_extension_detection_and_ipc_messages() -> Result<()> {
    for exe in [
        "test.cmd", "test.CMD", "test.bat", "test.BAT", "test.exe", "test.sh",
    ] {
        crate::check!(is_executable_file(exe));
    }
    crate::check!(!is_executable_file("test.txt"));
    crate::check!(!is_executable_file("test"));

    let msg = WorkerIpcMessage::ExecuteScript {
        ibs_script: InstallScript::new(),
        rbs_script: RollbackScript::new(),
        quarantine_dir: r"C:\Config.Msi".to_string(),
    };
    crate::check!(format!("{msg:?}").contains("ExecuteScript"));

    let progress = WorkerIpcMessage::ProgressUpdate {
        action: "InstallFiles".to_string(),
        current: 50,
        total: 100,
    };
    crate::check!(format!("{progress:?}").contains("ProgressUpdate"));

    let resp = WorkerIpcMessage::WorkerResponse {
        success: true,
        return_code: 0,
        error_message: None,
    };
    crate::check!(matches!(
        resp,
        WorkerIpcMessage::WorkerResponse { success: true, .. }
    ));

    let commit_msg = WorkerIpcMessage::CommitScript {
        quarantine_dir: r"C:\Config.Msi".to_string(),
    };
    crate::check!(format!("{commit_msg:?}").contains("CommitScript"));

    let rb_msg = WorkerIpcMessage::RollbackScript {
        rbs_script: RollbackScript::new(),
        quarantine_dir: r"C:\Config.Msi".to_string(),
    };
    crate::check!(format!("{rb_msg:?}").contains("RollbackScript"));

    let mut worker = WorkerContext::new();
    let mut is = InstallScript::new();
    is.push(ScriptOp::InstallService {
        name: "AppSvc".to_string(),
        display_name: "App Service".to_string(),
        service_type: 16,
        start_type: 2,
        binary_path: r"C:\app.exe".to_string(),
    });
    is.push(ScriptOp::StartService {
        name: "AppSvc".to_string(),
        arguments: None,
    });
    worker.execute_script(&is)?;
    crate::check!(worker.has_service("AppSvc") && worker.is_service_running("AppSvc"));

    let mut rs = RollbackScript::new();
    rs.push(RollbackOp::StopService {
        name: "AppSvc".to_string(),
    });
    rs.push(RollbackOp::DeleteService {
        name: "AppSvc".to_string(),
    });
    worker.execute_rollback(&rs)?;
    crate::check!(!worker.has_service("AppSvc") && !worker.is_service_running("AppSvc"));
    Ok(())
}

/// Verifies `WorkerContext` cabinet reader registration, `#` prefix lookup, case-insensitive extraction, and errors.
#[test]
fn test_worker_context_cabinet_extraction_and_accessors() -> Result<()> {
    let lf = char::from(10u8);
    let script_payload = format!("#!/bin/bash{lf}echo test{lf}");
    let mut cab_writer =
        crate::cab::writer::CabinetWriter::new(crate::cab::folder::CompressionType::Mszip);
    cab_writer.add_file("fil_script", script_payload.as_bytes())?;
    cab_writer.add_file("readme.txt", b"Documentation content")?;
    let cab_bytes = cab_writer.build()?;

    let mut worker = WorkerContext::new();
    crate::check!(!worker.has_cabinet("#data.cab"));
    crate::check!(worker
        .add_cabinet_bytes("bad.cab", b"not a valid cab")
        .is_err());
    crate::check!(WorkerContext::new()
        .with_cabinet_bytes("bad", b"not a valid cab")
        .is_err());

    worker.add_cabinet_bytes("#data.cab", &cab_bytes)?;
    crate::check!(worker.has_cabinet("#data.cab") && worker.has_cabinet("data.cab"));
    crate::check_eq!(worker.cabinet_readers().len(), 1);
    crate::check_eq!(
        worker.extract_cabinet_file(Some("#data.cab"), "fil_script")?,
        script_payload.as_bytes()
    );
    crate::check_eq!(
        worker.extract_cabinet_file(Some("data.cab"), "README.TXT")?,
        b"Documentation content"
    );
    crate::check_eq!(
        worker.extract_cabinet_file(Some("#DATA.CAB"), "README.TXT")?,
        b"Documentation content"
    );
    crate::check_eq!(
        worker.extract_cabinet_file(None, "readme.txt")?,
        b"Documentation content"
    );
    crate::check!(worker
        .extract_cabinet_file(Some("data.cab"), "nonexistent.file")
        .is_err());
    crate::check!(worker
        .extract_cabinet_file(Some("missing.cab"), "fil_script")
        .is_err());
    crate::check!(worker
        .extract_cabinet_file(None, "totally_missing.dat")
        .is_err());

    let reader = crate::cab::reader::CabinetReader::new(&cab_bytes)?;
    let worker_builder = WorkerContext::new()
        .with_cabinet_reader("reader.cab", reader)
        .with_cabinet_bytes("extra.cab", &cab_bytes)?;
    crate::check!(worker_builder.has_cabinet("reader.cab"));
    crate::check!(worker_builder.has_cabinet("#reader.cab"));
    crate::check!(worker_builder.has_cabinet("extra.cab"));

    let _ca = worker.custom_action_executor();
    let _ca_mut = worker.custom_action_executor_mut();
    let _eval_mut = worker.evaluation_context_mut();
    let mut new_eval = EvaluationContext::new();
    new_eval.set_property("CTX_TEST", "1");
    worker.set_evaluation_context(new_eval);
    crate::check_eq!(
        worker.evaluation_context().get_property("CTX_TEST"),
        Some("1")
    );

    crate::check!(worker.binaries().is_empty() && worker.get_binary("custom_bin").is_none());
    worker.add_binary("custom_bin", vec![10, 20, 30]);
    crate::check_eq!(worker.get_binary("custom_bin"), Some(&[10, 20, 30][..]));
    crate::check_eq!(worker.binaries().len(), 1);

    crate::check_eq!(worker.executed_actions().len(), 0);
    let mut act_script = InstallScript::new();
    act_script.push(ScriptOp::CreateFolder {
        path: "test_dir".to_string(),
    });
    worker.execute_script(&act_script)?;
    crate::check!(worker.has_executed_action("CreateFolder"));
    crate::check!(!worker.has_executed_action("NonExistentAction"));
    Ok(())
}

/// Verifies live and non-live filesystem script operations (`CopyFile`, `WriteFile`, `DeleteFile`, `RemoveFolder`, `ExtractCabinetFile`).
#[test]
fn test_worker_live_and_virtual_filesystem_operations() -> Result<()> {
    let temp_dir = std::env::temp_dir().join(format!("msi_tx_def_ops_{}", std::process::id()));
    if temp_dir.exists() {
        fs::remove_dir_all(&temp_dir)?;
    }
    let target_dir = temp_dir.join("target");
    let quarantine_dir = temp_dir.join("quarantine");
    fs::create_dir_all(&target_dir)?;

    let src_file = target_dir.join("src.txt");
    fs::write(&src_file, b"SOURCE_CONTENT")?;
    let del_file = target_dir.join("to_delete.txt");
    fs::write(&del_file, b"DELETE_ME")?;
    let rem_folder = target_dir.join("to_remove");
    fs::create_dir_all(&rem_folder)?;

    let exec = crate::execution::LiveWorkerExecutor::new(&quarantine_dir, "tx_edge_01");
    let mut worker = WorkerContext::new().with_live_executor(exec);

    let mut cab_writer =
        crate::cab::writer::CabinetWriter::new(crate::cab::folder::CompressionType::None);
    cab_writer.add_file("app.exe", b"binary_content")?;
    cab_writer.add_file("readme.txt", b"text_content")?;
    worker.add_cabinet_bytes("app.cab", &cab_writer.build()?)?;

    let src_str = src_file.to_string_lossy().to_string();
    let del_str = del_file.to_string_lossy().to_string();
    let rem_str = rem_folder.to_string_lossy().to_string();
    worker.pre_seed_file(&src_str, b"SOURCE_CONTENT");
    worker.pre_seed_file(&del_str, b"DELETE_ME");
    worker.filesystem_dirs.insert(rem_str.clone());
    worker
        .shortcuts
        .insert(r"C:\Users\Public\Desktop\Existing.lnk".to_string());
    worker.register_service("ExistingSvc");
    worker.start_service("ExistingSvc");
    worker.pre_seed_registry(
        2,
        r"Software\DeleteKey",
        Some("Val".to_string()),
        Some("X".to_string()),
    );

    let script = build_live_filesystem_script(&target_dir, &src_str, &del_str, &rem_str);
    worker.execute_script(&script)?;
    crate::check!(worker.get_file_content(&del_str).is_none());
    crate::check!(!worker.has_directory(&rem_str));
    crate::check!(!worker.has_shortcut(r"C:\Users\Public\Desktop\Existing.lnk"));
    crate::check!(!worker.has_service("ExistingSvc"));

    fs::remove_dir_all(&temp_dir)?;
    Ok(())
}

/// Builds the live filesystem [`InstallScript`] covering copy, write, cabinet extract, delete, registry, and service ops.
///
/// # Arguments
///
/// * `target_dir` - Destination directory path.
/// * `src_str` - Pre-seeded source file path string.
/// * `del_str` - Pre-seeded file path string to delete.
/// * `rem_str` - Pre-seeded directory path string to remove.
///
/// # Returns
///
/// Populated [`InstallScript`].
fn build_live_filesystem_script(
    target_dir: &std::path::Path,
    src_str: &str,
    del_str: &str,
    rem_str: &str,
) -> InstallScript {
    let mut script = InstallScript::new();
    for op in [
        ScriptOp::CopyFile {
            source: src_str.to_string(),
            destination: target_dir.join("run.exe").to_string_lossy().to_string(),
            overwrite: true,
        },
        ScriptOp::CopyFile {
            source: src_str.to_string(),
            destination: target_dir.join("dest.txt").to_string_lossy().to_string(),
            overwrite: true,
        },
        ScriptOp::WriteFile {
            destination: target_dir.join("script.sh").to_string_lossy().to_string(),
            content: b"#!/bin/sh".to_vec(),
        },
        ScriptOp::WriteFile {
            destination: target_dir.join("notes.md").to_string_lossy().to_string(),
            content: b"doc".to_vec(),
        },
        ScriptOp::ExtractCabinetFile {
            cabinet: "app.cab".to_string(),
            file_key: "app.exe".to_string(),
            destination: target_dir.join("cab_app.exe").to_string_lossy().to_string(),
        },
        ScriptOp::ExtractCabinetFile {
            cabinet: "app.cab".to_string(),
            file_key: "readme.txt".to_string(),
            destination: target_dir
                .join("cab_readme.txt")
                .to_string_lossy()
                .to_string(),
        },
        ScriptOp::DeleteFile {
            path: del_str.to_string(),
        },
        ScriptOp::RemoveFolder {
            path: rem_str.to_string(),
        },
        ScriptOp::DeleteFile {
            path: target_dir.join("missing.txt").to_string_lossy().to_string(),
        },
        ScriptOp::RemoveFolder {
            path: target_dir.join("missing_dir").to_string_lossy().to_string(),
        },
        ScriptOp::DeleteShortcut {
            link_path: r"C:\Users\Public\Desktop\Existing.lnk".to_string(),
        },
        ScriptOp::DeleteRegistry {
            root: 2,
            key: r"Software\DeleteKey".to_string(),
            name: Some("Val".to_string()),
        },
        ScriptOp::StopService {
            name: "ExistingSvc".to_string(),
        },
        ScriptOp::DeleteService {
            name: "ExistingSvc".to_string(),
        },
    ] {
        script.push(op);
    }
    script
}

/// Verifies non-live virtual filesystem fallback operations (`CopyFile` default bytes, missing `DeleteFile`/`RemoveFolder`).
#[test]
fn test_worker_virtual_filesystem_fallback_operations() -> Result<()> {
    let mut non_live = WorkerContext::new();
    let mut nl_script = InstallScript::new();
    nl_script.push(ScriptOp::CopyFile {
        source: "unseeded.txt".to_string(),
        destination: "fallback.txt".to_string(),
        overwrite: true,
    });
    nl_script.push(ScriptOp::DeleteFile {
        path: "missing.txt".to_string(),
    });
    nl_script.push(ScriptOp::RemoveFolder {
        path: "missing_dir".to_string(),
    });
    non_live.execute_script(&nl_script)?;
    crate::check_eq!(
        non_live.get_file_content("fallback.txt"),
        Some(b"DEFAULT_CONTENT".as_slice())
    );
    Ok(())
}

/// Verifies deferred custom action execution, mock/native detection, simulated failures, and live write errors.
#[test]
fn test_worker_deferred_custom_actions_and_live_write_errors() -> Result<()> {
    let mut worker_native = WorkerContext::new();
    worker_native
        .custom_action_executor_mut()
        .library_loader_mut()
        .register_function("EntryFn", mock_entry_fn);
    let mut script_native = InstallScript::new();
    script_native.push(ScriptOp::CustomAction {
        action: "NativeCA".to_string(),
        action_type: 1,
        source: "BinaryTable".to_string(),
        target: "EntryFn".to_string(),
    });
    worker_native.execute_script(&script_native)?;

    let mut worker_mock = WorkerContext::new();
    worker_mock
        .custom_action_executor_mut()
        .set_mock_result("MockedCA", 0);
    let mut script_mock = InstallScript::new();
    script_mock.push(ScriptOp::CustomAction {
        action: "MockedCA".to_string(),
        action_type: 1,
        source: "BinaryTable".to_string(),
        target: "Fn".to_string(),
    });
    worker_mock.execute_script(&script_mock)?;

    let mut ca_worker = WorkerContext::new();
    let mut ok_ca_script = InstallScript::new();
    ok_ca_script.push(ScriptOp::CustomAction {
        action: "MockFnAction".to_string(),
        action_type: 1,
        source: "BinaryTable".to_string(),
        target: "Fn".to_string(),
    });
    ok_ca_script.push(ScriptOp::CustomAction {
        action: "SetPropCA".to_string(),
        action_type: 51,
        source: "TARGET_PROP".to_string(),
        target: "CustomValue".to_string(),
    });
    ca_worker.execute_script(&ok_ca_script)?;
    crate::check_eq!(
        ca_worker.evaluation_context().get_property("TARGET_PROP"),
        Some("CustomValue")
    );

    let mut bad_ca_script = InstallScript::new();
    bad_ca_script.push(ScriptOp::CustomAction {
        action: "MockOtherAction".to_string(),
        action_type: 1,
        source: "BinaryTable".to_string(),
        target: "OtherFn".to_string(),
    });
    crate::check!(ca_worker.execute_script(&bad_ca_script).is_err());

    ca_worker.simulate_failure_at("FailSvc");
    let mut fail_svc = InstallScript::new();
    fail_svc.push(ScriptOp::InstallService {
        name: "FailSvc".to_string(),
        display_name: "Fail".to_string(),
        service_type: 0x10,
        start_type: 2,
        binary_path: r"C:\svc.exe".to_string(),
    });
    crate::check!(ca_worker.execute_script(&fail_svc).is_err());

    let mut missing_cab = InstallScript::new();
    missing_cab.push(ScriptOp::ExtractCabinetFile {
        cabinet: "MissingCab".to_string(),
        file_key: "File1".to_string(),
        destination: "/tmp/dest".to_string(),
    });
    crate::check!(WorkerContext::new().execute_script(&missing_cab).is_err());

    #[cfg(unix)]
    verify_unix_live_write_errors()?;
    Ok(())
}

/// Verifies live filesystem error propagation on invalid `/dev/null/...` destinations.
///
/// # Returns
///
/// `Ok(())` when all expected errors are returned.
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] if cabinet fixture creation fails.
#[cfg(unix)]
fn verify_unix_live_write_errors() -> Result<()> {
    let temp_quar = std::env::temp_dir().join(format!("msi_quar_ops_{}", std::process::id()));
    let live_exec = crate::execution::worker::LiveWorkerExecutor::new(&temp_quar, "session_ops");
    let mut worker = WorkerContext::new().with_live_executor(live_exec);
    worker.pre_seed_file("/tmp/src_dummy.txt", b"hello");

    let mut cab = crate::cab::writer::CabinetWriter::new(crate::cab::folder::CompressionType::None);
    cab.add_file("fil1", b"payload data")?;
    worker.add_cabinet_bytes("valid.cab", &cab.build()?)?;

    for bad_op in [
        ScriptOp::CreateFolder {
            path: "/dev/null/forbidden_dir".to_string(),
        },
        ScriptOp::CopyFile {
            source: "/tmp/src_dummy.txt".to_string(),
            destination: "/dev/null/forbidden_dest".to_string(),
            overwrite: false,
        },
        ScriptOp::WriteFile {
            destination: "/dev/null/forbidden_write".to_string(),
            content: b"test data".to_vec(),
        },
        ScriptOp::ExtractCabinetFile {
            cabinet: "valid.cab".to_string(),
            file_key: "fil1".to_string(),
            destination: "/dev/null/forbidden_extract".to_string(),
        },
    ] {
        let mut s = InstallScript::new();
        s.push(bad_op);
        crate::check!(worker.execute_script(&s).is_err());
    }
    if temp_quar.exists() {
        fs::remove_dir_all(&temp_quar)?;
    }
    Ok(())
}
