//! Transaction state machine markers, `Transaction<State>` container, IPC messages, and `InstallState`.

use crate::execution::costing::DiskCostEngine;
use crate::execution::properties::EvaluationContext;
use crate::execution::script::{InstallScript, RollbackScript};
use crate::wix::linker::LinkedDatabase;
use std::collections::HashMap;
use std::marker::PhantomData;

/// Windows Installer exit code indicating successful completion.
pub const ERROR_SUCCESS: u32 = 0;

/// Windows Installer fatal error exit code indicating transaction failure and rollback.
pub const ERROR_INSTALL_FAILURE: u32 = 1603;

/// Typestate marker: Transaction is created but uninitialized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uninitialized;

/// Typestate marker: Immediate phase completed, scripts compiled and disk cost finalized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prepared;

/// Typestate marker: Deferred execution script completed successfully by privileged worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Executed;

/// Typestate marker: Transaction committed, quarantine purged, product registered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Committed;

/// Typestate marker: Transaction aborted and rolled back in reverse chronological order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RolledBack;

/// IPC message exchanged between the unprivileged client and the privileged installation worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerIpcMessage {
    /// Command instructing the worker to execute the `.ibs` installation script.
    ExecuteScript {
        /// The compiled installation script.
        ibs_script: InstallScript,
        /// The compensating rollback script.
        rbs_script: RollbackScript,
        /// Quarantine folder path where `.rbf` files will be stored.
        quarantine_dir: String,
    },
    /// Command instructing the worker to commit the executed transaction.
    CommitScript {
        /// Quarantine folder path to purge.
        quarantine_dir: String,
    },
    /// Command instructing the worker to execute the rollback script.
    RollbackScript {
        /// The compensating rollback script.
        rbs_script: RollbackScript,
        /// Quarantine folder path to restore and cleanup.
        quarantine_dir: String,
    },
    /// Progress notification sent from worker back to client.
    ProgressUpdate {
        /// Current action being executed.
        action: String,
        /// Current completed ticks/units.
        current: u64,
        /// Total estimated ticks/units.
        total: u64,
    },
    /// Worker response summarizing operation completion.
    WorkerResponse {
        /// Whether the operation succeeded.
        success: bool,
        /// Return code (0 for success, 1603 for failure).
        return_code: u32,
        /// Diagnostic message if any.
        error_message: Option<String>,
    },
}

/// Standard Windows Installer product installation state per MSI SDK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum InstallState {
    /// Product configuration data is corrupted or invalid (-6).
    BadConfiguration = -6,
    /// An invalid parameter was passed to the query function (-2).
    InvalidArg = -2,
    /// Product is neither advertised nor installed (-1).
    Unknown = -1,
    /// Product is broken and needs repair (0).
    Broken = 0,
    /// Product is advertised but not installed locally (1).
    Advertised = 1,
    /// Product is absent / not installed (2).
    Absent = 2,
    /// Product is installed on the local computer (3).
    Local = 3,
    /// Product is run from the source medium (4).
    Source = 4,
    /// Product is installed with default features (5).
    Default = 5,
}

impl InstallState {
    /// Returns the standard integer code for this installation state.
    ///
    /// # Returns
    ///
    /// Standard MSI `INSTALLSTATE_*` integer code (`-6` through `5`).
    #[must_use]
    pub const fn to_i32(self) -> i32 {
        self as i32
    }

    /// Returns `true` if this installation state corresponds to an active or installed product.
    ///
    /// # Returns
    ///
    /// `true` for `Default`, `Local`, `Source`, or `Advertised`, `false` otherwise.
    #[must_use]
    pub const fn is_installed(self) -> bool {
        matches!(
            self,
            Self::Default | Self::Local | Self::Source | Self::Advertised
        )
    }

    /// Resolves a `ProductCode` or `UpgradeCode` against a registered map, normalizing optional braces and case.
    ///
    /// # Arguments
    ///
    /// * `registered` - Map of registered GUIDs to [`InstallState`].
    /// * `code` - Candidate GUID string.
    ///
    /// # Returns
    ///
    /// Matching [`InstallState`], or [`InstallState::Absent`] if not registered.
    #[must_use]
    pub(super) fn lookup(registered: &HashMap<String, Self>, code: &str) -> Self {
        if let Some(&state) = registered.get(code) {
            return state;
        }
        let trimmed = code.trim().trim_matches(|c| c == '{' || c == '}');
        for (k, &v) in registered {
            if k.trim()
                .trim_matches(|c| c == '{' || c == '}')
                .eq_ignore_ascii_case(trimmed)
            {
                return v;
            }
        }
        Self::Absent
    }
}

/// Operational state of a multi-package transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionState {
    /// Transaction has begun and accepts child packages or joining sessions.
    Active,
    /// Transaction has been committed successfully.
    Committed,
    /// Transaction has aborted and all child actions have been unwound in reverse order.
    RolledBack,
}

/// Record of an individual package chained inside a multi-package transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainedPackage {
    /// Path or stream identifier of the child package.
    pub package_path: String,
    /// Public properties forwarded to the child package.
    pub properties: HashMap<String, String>,
    /// Whether this package or service pre-existed on the host system prior to installation.
    pub preexisting: bool,
    /// Optional temporary file path if the MSI was extracted from an internal cabinet or binary stream.
    pub temp_extracted_path: Option<String>,
    /// Optional rollback script for unwinding actions performed by this package.
    pub rollback_script: Option<RollbackScript>,
}

/// Windows Installer Transaction engine parameterized by typestate.
#[derive(Debug)]
pub struct Transaction<State> {
    /// In-memory linked database.
    pub(super) database: LinkedDatabase,
    /// Property lookup and expression evaluation context.
    pub(super) context: EvaluationContext,
    /// Disk costing engine.
    pub(super) cost_engine: DiskCostEngine,
    /// Compiled deferred installation script (`.ibs`).
    pub(super) install_script: InstallScript,
    /// Compiled compensating rollback script (`.rbs`).
    pub(super) rollback_script: RollbackScript,
    /// Sequence table name to walk (e.g. `InstallExecuteSequence`).
    pub(super) sequence_table: String,
    /// Embedded cabinet payloads mapping cabinet stream name (e.g. `#cab1.cab`) to raw archive bytes.
    pub(super) embedded_cabinets: HashMap<String, Vec<u8>>,
    /// Typestate marker.
    pub(super) _state: PhantomData<State>,
}

impl<State> Transaction<State> {
    /// Returns a reference to the evaluation context.
    ///
    /// # Returns
    ///
    /// Reference to the active [`EvaluationContext`].
    #[must_use]
    pub const fn context(&self) -> &EvaluationContext {
        &self.context
    }

    /// Returns a mutable reference to the evaluation context.
    ///
    /// # Returns
    ///
    /// Mutable reference to the active [`EvaluationContext`].
    pub const fn context_mut(&mut self) -> &mut EvaluationContext {
        &mut self.context
    }

    /// Returns a reference to the linked database.
    ///
    /// # Returns
    ///
    /// Shared reference to the in-memory [`LinkedDatabase`].
    #[must_use]
    pub const fn database(&self) -> &LinkedDatabase {
        &self.database
    }
}

impl Transaction<Committed> {
    /// Returns return code `ERROR_SUCCESS` (`0`).
    ///
    /// # Returns
    ///
    /// [`ERROR_SUCCESS`] (`0`) indicating transaction completion.
    #[must_use]
    pub const fn return_code(&self) -> u32 {
        ERROR_SUCCESS
    }
}

impl Transaction<RolledBack> {
    /// Returns fatal installation failure return code `ERROR_INSTALL_FAILURE` (`1603`).
    ///
    /// # Returns
    ///
    /// [`ERROR_INSTALL_FAILURE`] (`1603`) indicating transaction abort and rollback.
    #[must_use]
    pub const fn return_code(&self) -> u32 {
        ERROR_INSTALL_FAILURE
    }
}
