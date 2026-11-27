//! Custom Action Execution Framework & MSI API C Shims.
//!
//! Grounded directly in official Microsoft Windows Installer SDK specifications:
//! - Custom action source types:
//!   - `msidbCustomActionTypeDll` (`0x0001`): Dynamic link library stored in `Binary` table.
//!   - `msidbCustomActionTypeExe` (`0x0002`): Executable file stored in `Binary` table.
//!   - `msidbCustomActionTypeTextData` (`0x0003`): Formatted text string formatted into property.
//!   - `msidbCustomActionTypeJScript` (`0x0005`): `JScript`/ECMAScript stored in `Binary` table.
//!   - `msidbCustomActionTypeVBScript` (`0x0006`): `VBScript` code stored in `Binary` table.
//!   - `msidbCustomActionTypeInstalledDll` (`0x0011`): Dynamic link library installed with product.
//!   - `msidbCustomActionTypeInstalledExe` (`0x0012`): Executable installed with product.
//!   - `msidbCustomActionTypeDirectory` (`0x0023`): Formatted string target directory path.
//!   - `msidbCustomActionTypeProperty` (`0x0033`): Target executable path formatted from property.
//! - Execution mode flags:
//!   - `msidbCustomActionTypeContinue` (`0x0040`): Asynchronous execution, ignore return code.
//!   - `msidbCustomActionTypeAsync` (`0x0080`): Asynchronous execution, wait at sequence end.
//!   - `msidbCustomActionTypeFirstSequence` (`0x0100`): Execute only once per multi-instance sequence.
//!   - `msidbCustomActionTypeOncePerProcess` (`0x0200`): Execute once per process lifecycle.
//!   - `msidbCustomActionTypeClientRepeat` (`0x0300`): Execute again in client if UI displayed.
//!   - `msidbCustomActionTypeInScript` (`0x0400`): Deferred execution within install transaction.
//!   - `msidbCustomActionTypeRollback` (`0x0100` | `0x0400`): Rollback execution (runs only on failure).
//!   - `msidbCustomActionTypeCommit` (`0x0200` | `0x0400`): Commit execution (runs only on success).
//!   - `msidbCustomActionTypeNoImpersonate` (`0x0800`): Elevated execution without user impersonation.
//! - MSI API C Shims for native shared libraries:
//!   - `MsiGetPropertyW`, `MsiSetPropertyW`, `MsiProcessMessage`, `MsiCreateRecord`,
//!     `MsiRecordSetStringW`, `MsiRecordSetInteger`, `MsiRecordGetStringW`, `MsiRecordGetInteger`,
//!     `MsiDoActionW`, `MsiEvaluateConditionW`, `MsiGetActiveDatabase`.

#![allow(
    clippy::significant_drop_tightening,
    non_snake_case,
    reason = "Win32 Msi* C-ABI shims use PascalCase export names and scoped lock guards"
)]

use std::collections::HashMap;
use std::sync::Mutex;

mod dispatch;
pub mod process;
pub mod session_api;
pub mod types;

#[cfg(test)]
mod tests;

pub use process::*;
pub use session_api::*;
pub use types::*;

/// Custom action execution simulator and coordinator.
#[derive(Debug)]
pub struct CustomActionExecutor {
    /// Mock execution results mapping action name to desired return code.
    pub(super) mock_results: HashMap<String, u32>,
    /// Native library loader for dynamic custom actions.
    pub(super) library_loader: super::native_action::NativeLibraryLoader,
    /// Subprocess runner for native executable custom actions.
    pub(super) subprocess_runner: super::native_action::SubprocessRunner,
    /// Optional offline execution policy for bare-metal sysroots.
    pub(super) offline_policy: Option<crate::execution::bare_metal::OfflineExecutionPolicy>,
    /// Extracted Binary table payloads for native DLL / script actions.
    pub(super) binaries: HashMap<String, Vec<u8>>,
    /// Execution log messages captured from child process output and custom actions.
    pub(super) execution_logs: Mutex<Vec<String>>,
}

impl Default for CustomActionExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for CustomActionExecutor {
    fn clone(&self) -> Self {
        Self {
            mock_results: self.mock_results.clone(),
            library_loader: self.library_loader.clone(),
            subprocess_runner: self.subprocess_runner,
            offline_policy: self.offline_policy.clone(),
            binaries: self.binaries.clone(),
            execution_logs: Mutex::new(
                self.execution_logs
                    .lock()
                    .map_or_else(|_| Vec::new(), |l| l.clone()),
            ),
        }
    }
}

impl CustomActionExecutor {
    /// Creates a new [`CustomActionExecutor`].
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mock_results: HashMap::new(),
            library_loader: super::native_action::NativeLibraryLoader::default(),
            subprocess_runner: super::native_action::SubprocessRunner::default(),
            offline_policy: None,
            binaries: HashMap::new(),
            execution_logs: Mutex::new(Vec::new()),
        }
    }

    /// Returns the captured execution log messages from custom action processes.
    ///
    /// # Returns
    ///
    /// Vector of captured log lines.
    #[must_use]
    pub fn execution_logs(&self) -> Vec<String> {
        self.execution_logs
            .lock()
            .map_or_else(|_| Vec::new(), |l| l.clone())
    }

    /// Clears the captured execution logs.
    pub fn clear_execution_logs(&self) {
        if let Ok(mut l) = self.execution_logs.lock() {
            l.clear();
        }
    }

    /// Records a log entry into the execution logs.
    ///
    /// # Arguments
    ///
    /// * `msg` - Log message string.
    pub fn log(&self, msg: impl Into<String>) {
        if let Ok(mut l) = self.execution_logs.lock() {
            l.push(msg.into());
        }
    }

    /// Attaches an extracted binary payload.
    ///
    /// If the payload is a native shared library, extracts it into a secure sandbox
    /// and pre-loads it for dynamic invocation.
    ///
    /// # Arguments
    ///
    /// * `name` - Binary stream key name.
    /// * `bytes` - Raw binary byte vector.
    fn add_binary_internal(&mut self, name: &str, bytes: Vec<u8>) {
        let name_str = name.to_string();
        let format = super::native_action::BinaryFormat::detect(&bytes);
        if format != super::native_action::BinaryFormat::Unknown {
            if let Ok(path) = self.library_loader.extract_to_sandbox(&name_str, &bytes) {
                if let Err(err) = self.library_loader.load_library(&path) {
                    self.log(format!("Library preload note for '{name_str}': {err}"));
                }
            }
        }
        self.binaries.insert(name_str, bytes);
    }

    /// Attaches an arbitrary binary payload stream into the executor environment.
    ///
    /// If the payload is a native shared library, extracts it into a secure sandbox
    /// and pre-loads it for dynamic invocation.
    ///
    /// # Arguments
    ///
    /// * `name` - Binary stream key name.
    /// * `bytes` - Raw binary byte vector.
    pub fn add_binary(&mut self, name: impl AsRef<str>, bytes: Vec<u8>) {
        self.add_binary_internal(name.as_ref(), bytes);
    }

    /// Builder pattern helper to attach a binary payload.
    ///
    /// # Arguments
    ///
    /// * `name` - Binary stream key name.
    /// * `bytes` - Raw binary byte vector.
    ///
    /// # Returns
    ///
    /// Updated [`CustomActionExecutor`].
    #[must_use]
    pub fn with_binary(mut self, name: impl AsRef<str>, bytes: Vec<u8>) -> Self {
        self.add_binary(name, bytes);
        self
    }

    /// Builder pattern helper to attach multiple binary payloads.
    ///
    /// # Arguments
    ///
    /// * `binaries` - Map of binary keys to raw byte vectors.
    ///
    /// # Returns
    ///
    /// Updated [`CustomActionExecutor`].
    #[must_use]
    pub fn with_binaries(mut self, binaries: HashMap<String, Vec<u8>>) -> Self {
        for (k, v) in binaries {
            self.add_binary(&k, v);
        }
        self
    }

    /// Returns a reference to all attached binary payloads.
    ///
    /// # Returns
    ///
    /// Reference to the internal binary map.
    #[must_use]
    pub const fn binaries(&self) -> &HashMap<String, Vec<u8>> {
        &self.binaries
    }

    /// Attaches an [`crate::execution::bare_metal::OfflineExecutionPolicy`] for offline sysroots.
    ///
    /// # Arguments
    ///
    /// * `policy` - Policy governing execution safety and mocking.
    ///
    /// # Returns
    ///
    /// Updated [`CustomActionExecutor`].
    #[must_use]
    pub fn with_offline_policy(
        mut self,
        policy: crate::execution::bare_metal::OfflineExecutionPolicy,
    ) -> Self {
        self.offline_policy = Some(policy);
        self
    }

    /// Returns an optional reference to the attached [`crate::execution::bare_metal::OfflineExecutionPolicy`].
    ///
    /// # Returns
    ///
    /// Optional reference to the offline execution policy.
    #[must_use]
    pub const fn offline_policy(
        &self,
    ) -> Option<&crate::execution::bare_metal::OfflineExecutionPolicy> {
        self.offline_policy.as_ref()
    }

    /// Sets a mock return code for a specific action name (useful for test harnesses).
    ///
    /// # Arguments
    ///
    /// * `action` - Action name.
    /// * `code` - Exit code (0 for success, 1603 for failure).
    pub fn set_mock_result(&mut self, action: impl Into<String>, code: u32) {
        self.mock_results.insert(action.into(), code);
    }

    /// Checks whether an action has an explicit mock result registered.
    ///
    /// # Arguments
    ///
    /// * `action` - Action name.
    ///
    /// # Returns
    ///
    /// `true` if mock result exists, `false` otherwise.
    #[must_use]
    pub fn has_mock_result(&self, action: &str) -> bool {
        self.mock_results.contains_key(action)
    }

    /// Checks whether a native function or library is registered for dynamic execution.
    ///
    /// # Arguments
    ///
    /// * `symbol` - Symbol or entry point name.
    ///
    /// # Returns
    ///
    /// `true` if symbol is registered or library loaded, `false` otherwise.
    #[must_use]
    pub fn has_native_function(&self, symbol: &str) -> bool {
        self.library_loader.has_function(symbol)
    }

    /// Returns a mutable reference to the internal [`super::native_action::NativeLibraryLoader`].
    ///
    /// # Returns
    ///
    /// Mutable reference to the internal library loader.
    pub const fn library_loader_mut(&mut self) -> &mut super::native_action::NativeLibraryLoader {
        &mut self.library_loader
    }

    /// Returns a reference to the internal [`super::native_action::NativeLibraryLoader`].
    ///
    /// # Returns
    ///
    /// Reference to the internal library loader.
    #[must_use]
    pub const fn library_loader(&self) -> &super::native_action::NativeLibraryLoader {
        &self.library_loader
    }

    /// Returns a mutable reference to the internal [`super::native_action::SubprocessRunner`].
    ///
    /// # Returns
    ///
    /// Mutable reference to the internal subprocess runner.
    pub const fn subprocess_runner_mut(&mut self) -> &mut super::native_action::SubprocessRunner {
        &mut self.subprocess_runner
    }

    /// Returns a reference to the internal [`super::native_action::SubprocessRunner`].
    ///
    /// # Returns
    ///
    /// Reference to the internal subprocess runner.
    #[must_use]
    pub const fn subprocess_runner(&self) -> &super::native_action::SubprocessRunner {
        &self.subprocess_runner
    }

    /// Executes a custom action definition against the active evaluation context.
    ///
    /// # Arguments
    ///
    /// * `action` - The [`CustomActionDefinition`] to execute.
    /// * `context` - Active [`EvaluationContext`](crate::execution::properties::EvaluationContext).
    ///
    /// # Returns
    ///
    /// Action return code (`0` for success).
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError::CustomActionFailed`] if execution fails.
    pub fn execute(
        &self,
        action: &CustomActionDefinition,
        context: &mut crate::execution::properties::EvaluationContext,
    ) -> crate::error::Result<u32> {
        dispatch::execute_action(self, action, context)
    }
}
