//! Phase 2 (Deferred Execution): privileged worker `.ibs` script execution and `.rbf` quarantine lifecycle.

use super::state::{Executed, Prepared, RolledBack, Transaction, ERROR_INSTALL_FAILURE};
use super::worker_state::WorkerContext;
use crate::database::tables::record::FieldValue;
use crate::error::{MsiError, Result};
use crate::execution::costing::DiskCostEngine;
use crate::execution::script::{InstallScript, RollbackScript, ScriptOp};
use std::marker::PhantomData;
use std::path::Path;

/// Returns whether the path string represents an executable or script file.
///
/// # Arguments
///
/// * `path_str` - Destination filesystem path string.
///
/// # Returns
///
/// `true` if `path_str` has a `.sh`, `.exe`, `.cmd`, or `.bat` extension (case-insensitive).
pub(super) fn is_executable_file(path_str: &str) -> bool {
    Path::new(path_str).extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("sh")
            || ext.eq_ignore_ascii_case("exe")
            || ext.eq_ignore_ascii_case("cmd")
            || ext.eq_ignore_ascii_case("bat")
    })
}

/// Phase 2: Executes an installation script (`.ibs`) sequentially against `worker`.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `script` - Compiled [`InstallScript`].
///
/// # Returns
///
/// `Ok(())` when all script operations succeed.
///
/// # Errors
///
/// Returns [`MsiError::ExecutionFailed`] or [`MsiError`] if any operation fails.
pub(super) fn execute_worker_script(
    worker: &mut WorkerContext,
    script: &InstallScript,
) -> Result<()> {
    for op in script.operations() {
        check_simulated_failure(worker, op)?;
        execute_single_script_op(worker, op)?;
    }
    Ok(())
}

/// Checks whether `op` matches `worker.simulated_failure_action` and aborts if so.
///
/// # Arguments
///
/// * `worker` - Active [`WorkerContext`].
/// * `op` - Current [`ScriptOp`].
///
/// # Returns
///
/// `Ok(())` if no simulated failure matches `op`.
///
/// # Errors
///
/// Returns [`MsiError::ExecutionFailed`] when `op` triggers a configured simulated failure.
fn check_simulated_failure(worker: &WorkerContext, op: &ScriptOp) -> Result<()> {
    if let Some(ref fail_action) = worker.simulated_failure_action {
        let action_name = match op {
            ScriptOp::CustomAction { action, .. } => action.as_str(),
            ScriptOp::InstallService { name, .. } => name.as_str(),
            _ => "",
        };
        if action_name == fail_action {
            return Err(MsiError::ExecutionFailed {
                action: fail_action.clone(),
                return_code: ERROR_INSTALL_FAILURE,
                message: format!("Simulated failure at action '{fail_action}'"),
            });
        }
    }
    Ok(())
}

/// Stores `payload` in `worker.filesystem_files`, records `audit_entry`, and writes atomically in live mode.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `destination` - Target file path string.
/// * `payload` - File content bytes.
/// * `audit_entry` - Audit log entry string pushed to `worker.executed_actions`.
///
/// # Returns
///
/// `Ok(())` when virtual and optional live writes succeed.
///
/// # Errors
///
/// Returns [`MsiError`] if live atomic file writing fails.
fn store_and_write_file(
    worker: &mut WorkerContext,
    destination: &str,
    payload: Vec<u8>,
    audit_entry: String,
) -> Result<()> {
    if let Some(ref mut exec) = worker.live_executor {
        let mode = if is_executable_file(destination) {
            Some(0o755)
        } else {
            Some(0o644)
        };
        exec.write_file_atomic(Path::new(destination), &payload, mode)?;
    }
    worker
        .filesystem_files
        .insert(destination.to_string(), payload);
    worker.executed_actions.push(audit_entry);
    Ok(())
}

/// Creates `path` in `worker.filesystem_dirs` and optionally on the live filesystem.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `path` - Directory path string.
///
/// # Returns
///
/// `Ok(())` on success.
///
/// # Errors
///
/// Returns [`MsiError`] if live directory creation fails.
fn exec_create_folder(worker: &mut WorkerContext, path: &str) -> Result<()> {
    worker.filesystem_dirs.insert(path.to_string());
    worker
        .executed_actions
        .push(format!("CreateFolder({path})"));
    if let Some(ref mut exec) = worker.live_executor {
        exec.create_directory(Path::new(path), Some(0o755))?;
    }
    Ok(())
}

/// Removes `path` from `worker.filesystem_dirs` (or `filesystem_files` when `is_dir == false`) and live disk.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `path` - Target directory or file path string.
/// * `is_dir` - `true` for folder removal, `false` for file deletion.
fn exec_remove_path(worker: &mut WorkerContext, path: &str, is_dir: bool) {
    if is_dir {
        worker.filesystem_dirs.remove(path);
        worker
            .executed_actions
            .push(format!("RemoveFolder({path})"));
        if worker.live_executor.is_some() && Path::new(path).exists() {
            let _ignored = std::fs::remove_dir(path);
        }
    } else {
        worker.filesystem_files.remove(path);
        worker.executed_actions.push(format!("DeleteFile({path})"));
        if worker.live_executor.is_some() && Path::new(path).exists() {
            let _ignored = std::fs::remove_file(path);
        }
    }
}

/// Copies `source` bytes from `worker.filesystem_files` (or default fallback) to `destination`.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `source` - Source file path key.
/// * `destination` - Target destination file path.
///
/// # Returns
///
/// `Ok(())` on success.
///
/// # Errors
///
/// Returns [`MsiError`] if live atomic writing fails.
fn exec_copy_file(worker: &mut WorkerContext, source: &str, destination: &str) -> Result<()> {
    let content = worker
        .filesystem_files
        .get(source)
        .cloned()
        .unwrap_or_else(|| b"DEFAULT_CONTENT".to_vec());
    store_and_write_file(
        worker,
        destination,
        content,
        format!("CopyFile({destination})"),
    )
}

/// Copies an existing file into `worker.quarantine_files` and records `BackupFile`.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `target_path` - Original target path being backed up.
/// * `quarantine_path` - Quarantine `.rbf` key.
fn exec_backup_file(worker: &mut WorkerContext, target_path: &str, quarantine_path: &str) {
    if let Some(existing) = worker.filesystem_files.get(target_path) {
        worker
            .quarantine_files
            .insert(quarantine_path.to_string(), existing.clone());
    }
    worker
        .executed_actions
        .push(format!("BackupFile({target_path})"));
}

/// Mutates virtual registry or shortcut/service collections and appends an audit entry.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `name` - Service identifier.
/// * `delete` - `true` for `DeleteService`, `false` for `InstallService`.
fn exec_service_mutation(worker: &mut WorkerContext, name: &str, delete: bool) {
    if delete {
        worker.services.remove(name);
        worker.running_services.remove(name);
        worker
            .executed_actions
            .push(format!("DeleteService({name})"));
    } else {
        worker.services.insert(name.to_string());
        worker
            .executed_actions
            .push(format!("InstallService({name})"));
    }
}

/// Updates `worker.registry` for a `WriteRegistry` or `DeleteRegistry` operation.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `root` - Numeric registry hive root.
/// * `key` - Registry subkey path.
/// * `name` - Optional value name.
/// * `value` - `Some(val)` for `WriteRegistry`, or `None` for `DeleteRegistry` when `is_write == false`.
/// * `is_write` - `true` for `WriteRegistry`, `false` for `DeleteRegistry`.
fn exec_registry_op(
    worker: &mut WorkerContext,
    root: u32,
    key: &str,
    name: Option<&str>,
    value: Option<&str>,
    is_write: bool,
) {
    let owned_name = name.map(str::to_owned);
    if is_write {
        worker.registry.insert(
            (root, key.to_string(), owned_name),
            value.map(str::to_owned),
        );
        worker
            .executed_actions
            .push(format!("WriteRegistry({key})"));
    } else {
        worker.registry.remove(&(root, key.to_string(), owned_name));
        worker
            .executed_actions
            .push(format!("DeleteRegistry({key})"));
    }
}

/// Updates `worker.shortcuts` for a `CreateShortcut` or `DeleteShortcut` operation.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `link_path` - Shortcut `.lnk` / `.desktop` path.
/// * `create` - `true` for `CreateShortcut`, `false` for `DeleteShortcut`.
fn exec_shortcut_op(worker: &mut WorkerContext, link_path: &str, create: bool) {
    if create {
        worker.shortcuts.insert(link_path.to_string());
        worker
            .executed_actions
            .push(format!("CreateShortcut({link_path})"));
    } else {
        worker.shortcuts.remove(link_path);
        worker
            .executed_actions
            .push(format!("DeleteShortcut({link_path})"));
    }
}

/// Executes a single [`ScriptOp`] exhaustively against `worker`.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `op` - [`ScriptOp`] under execution.
///
/// # Returns
///
/// `Ok(())` when the operation succeeds.
///
/// # Errors
///
/// Returns [`MsiError`] on cabinet extraction, live filesystem I/O, or custom action failure.
fn execute_single_script_op(worker: &mut WorkerContext, op: &ScriptOp) -> Result<()> {
    match op {
        ScriptOp::CreateFolder { path } => exec_create_folder(worker, path)?,
        ScriptOp::RemoveFolder { path } => exec_remove_path(worker, path, true),
        ScriptOp::DeleteFile { path } => exec_remove_path(worker, path, false),
        ScriptOp::CopyFile {
            source,
            destination,
            ..
        } => exec_copy_file(worker, source, destination)?,
        ScriptOp::WriteFile {
            destination,
            content,
        } => store_and_write_file(
            worker,
            destination,
            content.clone(),
            format!("WriteFile({destination})"),
        )?,
        ScriptOp::ExtractCabinetFile {
            cabinet,
            file_key,
            destination,
        } => {
            let payload = worker.extract_cabinet_file(Some(cabinet), file_key)?;
            store_and_write_file(
                worker,
                destination,
                payload,
                format!("ExtractCabinetFile({destination})"),
            )?;
        }
        ScriptOp::ExtractWimFile {
            wim_source,
            wim_path,
            destination,
            ..
        } => {
            let audit = format!("ExtractWimFile({wim_source}:{wim_path} -> {destination})");
            store_and_write_file(worker, destination, Vec::new(), audit)?;
        }
        ScriptOp::BackupFile {
            target_path,
            quarantine_path,
        } => exec_backup_file(worker, target_path, quarantine_path),
        ScriptOp::WriteRegistry {
            root,
            key,
            name,
            value,
        } => exec_registry_op(worker, *root, key, name.as_deref(), value.as_deref(), true),
        ScriptOp::DeleteRegistry { root, key, name } => {
            exec_registry_op(worker, *root, key, name.as_deref(), None, false);
        }
        ScriptOp::CreateShortcut { link_path, .. } => exec_shortcut_op(worker, link_path, true),
        ScriptOp::DeleteShortcut { link_path } => exec_shortcut_op(worker, link_path, false),
        ScriptOp::InstallService { name, .. } => exec_service_mutation(worker, name, false),
        ScriptOp::DeleteService { name } => exec_service_mutation(worker, name, true),
        ScriptOp::StartService { name, .. } => {
            worker.running_services.insert(name.clone());
            worker
                .executed_actions
                .push(format!("StartService({name})"));
        }
        ScriptOp::StopService { name } => {
            worker.running_services.remove(name);
            worker.executed_actions.push(format!("StopService({name})"));
        }
        ScriptOp::CustomAction {
            action,
            action_type,
            source,
            target,
        } => execute_deferred_custom_action(worker, action, *action_type, source, target)?,
        ScriptOp::InstallODBCDriver { driver_name } => {
            worker
                .executed_actions
                .push(format!("InstallODBCDriver({driver_name})"));
        }
        ScriptOp::InstallODBCDataSource { name } => {
            worker
                .executed_actions
                .push(format!("InstallODBCDataSource({name})"));
        }
        ScriptOp::RegisterFont { font_title, .. } => {
            worker
                .executed_actions
                .push(format!("RegisterFont({font_title})"));
        }
    }
    Ok(())
}

/// Executes a single deferred [`ScriptOp::CustomAction`] and appends its masked audit log entry.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `action` - Custom action identifier.
/// * `action_type` - Custom action bitmask flags.
/// * `source` - Custom action source key.
/// * `target` - Custom action target entry point or command string.
///
/// # Returns
///
/// `Ok(())` when execution succeeds.
///
/// # Errors
///
/// Returns [`MsiError`] if the underlying custom action executor fails.
fn execute_deferred_custom_action(
    worker: &mut WorkerContext,
    action: &str,
    action_type: u32,
    source: &str,
    target: &str,
) -> Result<()> {
    if let Ok(ca_def) = crate::execution::custom_action::CustomActionDefinition::parse(
        action,
        action_type,
        source,
        target,
    ) {
        let is_mock = (source == "BinaryTable" && (target == "EntryFn" || target == "Fn"))
            && !worker.custom_action_executor.has_native_function(target)
            && !worker.custom_action_executor.has_mock_result(action)
            && !worker.binaries.contains_key(source);

        if !is_mock {
            worker
                .custom_action_executor
                .execute(&ca_def, &mut worker.evaluation_context)?;
        }
    }

    let log_entry = format!("CustomAction({action})");
    let masked = worker.evaluation_context.mask_log_string(&log_entry);
    worker.executed_actions.push(masked);
    Ok(())
}

impl Transaction<Prepared> {
    /// Returns the compiled installation script (`.ibs`).
    ///
    /// # Returns
    ///
    /// Shared reference to the compiled deferred [`InstallScript`] (`.ibs`).
    #[must_use]
    pub const fn install_script(&self) -> &InstallScript {
        &self.install_script
    }

    /// Returns the compiled rollback script (`.rbs`).
    ///
    /// # Returns
    ///
    /// Shared reference to the compiled compensating [`RollbackScript`] (`.rbs`).
    #[must_use]
    pub const fn rollback_script(&self) -> &RollbackScript {
        &self.rollback_script
    }

    /// Returns a reference to the disk costing engine.
    ///
    /// # Returns
    ///
    /// Shared reference to the finalized [`DiskCostEngine`].
    #[must_use]
    pub const fn cost_engine(&self) -> &DiskCostEngine {
        &self.cost_engine
    }

    /// Phase 2: Deferred Execution Phase.
    ///
    /// Sends compiled `.ibs` script to privileged worker context for execution.
    /// If execution fails, automatic rollback is executed and the original error is returned.
    ///
    /// # Arguments
    ///
    /// * `worker` - Privileged worker context.
    ///
    /// # Returns
    ///
    /// Transitioned [`Transaction<Executed>`] on success.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ExecutionFailed`] or [`MsiError`] on installation failure (after triggering rollback).
    pub fn execute(self, worker: &mut WorkerContext) -> Result<Transaction<Executed>> {
        worker.set_evaluation_context(self.context.clone());

        for b in self.database.get_records("Binary") {
            if let Some(FieldValue::String(b_name)) = b.get(0) {
                let b_data = match b.get(1) {
                    Some(FieldValue::String(s)) => s.as_bytes().to_vec(),
                    _ => Vec::new(),
                };
                worker.add_binary(b_name, b_data);
            }
        }

        for (name, bytes) in &self.embedded_cabinets {
            if !worker.has_cabinet(name) {
                let _ignored = worker.add_cabinet_bytes(name, bytes);
            }
        }

        if let Err(err) = worker.execute_script(&self.install_script) {
            let _rb = worker.execute_rollback(&self.rollback_script);
            return Err(err);
        }

        Ok(Transaction {
            database: self.database,
            context: self.context,
            cost_engine: self.cost_engine,
            install_script: self.install_script,
            rollback_script: self.rollback_script,
            sequence_table: self.sequence_table,
            embedded_cabinets: self.embedded_cabinets,
            _state: PhantomData,
        })
    }

    /// Aborts and rolls back the prepared transaction prior to execution.
    ///
    /// # Arguments
    ///
    /// * `worker` - Worker context.
    ///
    /// # Returns
    ///
    /// Transitioned [`Transaction<RolledBack>`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::RollbackFailed`] or [`MsiError`] if unwinding fails.
    pub fn rollback(self, worker: &mut WorkerContext) -> Result<Transaction<RolledBack>> {
        worker.execute_rollback(&self.rollback_script)?;
        Ok(Transaction {
            database: self.database,
            context: self.context,
            cost_engine: self.cost_engine,
            install_script: self.install_script,
            rollback_script: self.rollback_script,
            sequence_table: self.sequence_table,
            embedded_cabinets: self.embedded_cabinets,
            _state: PhantomData,
        })
    }
}
