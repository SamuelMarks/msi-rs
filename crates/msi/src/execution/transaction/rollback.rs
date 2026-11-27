//! Phase 3 (Commit & Rollback): quarantine finalization and reverse-chronological `.rbs` rollback unwinding.

use super::state::{Committed, Executed, RolledBack, Transaction};
use super::worker_state::WorkerContext;
use crate::error::Result;
use crate::execution::script::{RollbackOp, RollbackScript};
use std::marker::PhantomData;

/// Phase 3 (Rollback): Plays the compensating rollback script in reverse chronological order.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `script` - The [`RollbackScript`] to execute.
///
/// # Returns
///
/// `Ok(())` when rollback unwinding finishes.
///
/// # Errors
///
/// Returns [`crate::MsiError`] if live worker or bare-metal rollback encounters an error.
pub(super) fn execute_worker_rollback(
    worker: &mut WorkerContext,
    script: &RollbackScript,
) -> Result<()> {
    for op in script.operations().iter().rev() {
        match op {
            RollbackOp::RestoreQuarantinedFile {
                target_path,
                quarantine_path,
            } => {
                if let Some(content) = worker.quarantine_files.remove(quarantine_path) {
                    worker.filesystem_files.insert(target_path.clone(), content);
                }
            }
            RollbackOp::DeleteCreatedFile { path } => {
                worker.filesystem_files.remove(path);
            }
            RollbackOp::DeleteCreatedFolder { path } => {
                worker.filesystem_dirs.remove(path);
            }
            RollbackOp::RestoreRegistry {
                root,
                key,
                name,
                previous_value,
                existed,
            } => {
                if *existed {
                    worker
                        .registry
                        .insert((*root, key.clone(), name.clone()), previous_value.clone());
                } else {
                    worker.registry.remove(&(*root, key.clone(), name.clone()));
                }
            }
            RollbackOp::DeleteShortcut { link_path } => {
                worker.shortcuts.remove(link_path);
            }
            RollbackOp::DeleteService { name } => {
                worker.services.remove(name);
                worker.running_services.remove(name);
            }
            RollbackOp::StopService { name } => {
                worker.running_services.remove(name);
            }
            RollbackOp::RollbackCustomAction {
                action,
                action_type,
                source,
                target,
            } => {
                if let Ok(ca_def) = crate::execution::custom_action::CustomActionDefinition::parse(
                    action,
                    *action_type,
                    source,
                    target,
                ) {
                    let _ignored = worker
                        .custom_action_executor
                        .execute(&ca_def, &mut worker.evaluation_context);
                }
                worker
                    .executed_actions
                    .push(format!("RollbackCustomAction({action})"));
            }
            RollbackOp::UninstallODBCDriver { driver_name } => {
                worker
                    .executed_actions
                    .push(format!("UninstallODBCDriver({driver_name})"));
            }
            RollbackOp::UninstallODBCDataSource { name } => {
                worker
                    .executed_actions
                    .push(format!("UninstallODBCDataSource({name})"));
            }
            RollbackOp::UnregisterFont { font_title, .. } => {
                worker
                    .executed_actions
                    .push(format!("UnregisterFont({font_title})"));
            }
        }
    }

    worker.quarantine_files.clear();
    if let Some(ref mut exec) = worker.live_executor {
        exec.rollback()?;
    }
    if let Some(ref mut bm_journal) = worker.bare_metal_journal {
        bm_journal.execute_rollback()?;
    }
    Ok(())
}

/// Phase 3 (Commit): Purges quarantine storage files and finalizes installation.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
///
/// # Returns
///
/// `Ok(())` when commit cleanup finishes.
///
/// # Errors
///
/// Returns [`crate::MsiError`] on live worker commit failure.
pub(super) fn commit_worker(worker: &mut WorkerContext) -> Result<()> {
    worker.quarantine_files.clear();
    worker.executed_actions.push("CommitSuccess".to_string());
    if let Some(ref mut exec) = worker.live_executor {
        exec.commit()?;
    }
    Ok(())
}

impl Transaction<Executed> {
    /// Phase 3 (Commit): Finalizes installation, purges quarantine files, registers product.
    ///
    /// # Arguments
    ///
    /// * `worker` - Privileged worker context.
    ///
    /// # Returns
    ///
    /// Transitioned [`Transaction<Committed>`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] on commit failure.
    pub fn commit(self, worker: &mut WorkerContext) -> Result<Transaction<Committed>> {
        worker.commit()?;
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

    /// Phase 3 (Rollback): Unwinds deferred execution changes in reverse chronological order.
    ///
    /// # Arguments
    ///
    /// * `worker` - Privileged worker context.
    ///
    /// # Returns
    ///
    /// Transitioned [`Transaction<RolledBack>`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if unwinding fails.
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
