//! Two-Phase Transaction & Rollback Engine Specification.
//!
//! Grounded directly in official Microsoft Windows Installer specifications:
//! - **Phase 1: Immediate Execution Phase (Client Context):**
//!   - Sequence table walking (`InstallExecuteSequence`, `AdminExecuteSequence`, etc.)
//!   - Dynamic action condition evaluation using [`EvaluationContext`].
//!   - Disk costing lifecycle (`CostInitialize`, `FileCost`, `CostFinalize`).
//!   - Compiling execution commands into structured `.ibs` installation script.
//!   - Compiling compensating reverse commands into `.rbs` rollback script.
//! - **Phase 2: Deferred Execution Phase (Privileged Worker Context):**
//!   - IPC message boundary transition to privileged worker.
//!   - Quarantine rollback storage management (`.rbf` files).
//!   - Atomic file installations and temporary replacements.
//!   - Registry journal recording prior values.
//!   - Shortcut and service creation.
//! - **Phase 3: Commit / Rollback Handling:**
//!   - Commit: Run commit actions, purge quarantine files and rollback scripts, finalize product registration.
//!   - Rollback: Reverse chronological unwinding of rollback script, restoring quarantined files,
//!     removing installed files/directories, restoring registry keys, returning `1603` (`ERROR_INSTALL_FAILURE`).

pub mod chainer;
mod component_refs;
mod deferred;
mod file_ops;
mod immediate;
mod registry_ops;
mod rollback;
mod state;
mod system_ops;
mod worker_state;

#[cfg(test)]
mod tests;

pub use self::chainer::{ChainedPackage, MultiPackageTransactionManager};
pub use self::immediate::{parse_default_dir, parse_file_name};
pub use self::state::{
    Committed, Executed, InstallState, Prepared, RolledBack, Transaction, TransactionState,
    Uninitialized, WorkerIpcMessage, ERROR_INSTALL_FAILURE, ERROR_SUCCESS,
};
pub use self::worker_state::WorkerContext;

use self::immediate::MediaDisk;
use crate::execution::costing::DiskCostEngine;
use crate::execution::properties::EvaluationContext;
use crate::execution::script::{RollbackOp, ScriptOp};
