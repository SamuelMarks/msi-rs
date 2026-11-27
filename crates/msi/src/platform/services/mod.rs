//! Unified Service Control Manager & Cross-Platform Daemon Bridge.
//!
//! Connects MSI `ServiceInstall` and `ServiceControl` table rows to both the
//! state-tracked Win32 [`NativeScm`] provider (`scm`) and the cross-platform
//! POSIX/Windows [`HostSupervisorExecutor`] (`systemd`, `launchd`, `rc.d`, `SMF`, `SCM`).

pub mod scm;

use crate::error::{MsiError, Result};
use crate::platform::daemon::{
    HostSupervisorExecutor, ServiceControlAction, ServiceDefinition as DaemonServiceDefinition,
    SupervisorType,
};
use crate::platform::paths::TargetOs;
use std::path::{Path, PathBuf};

pub use self::scm::{NativeScm, ServiceControlManager, ServiceDefinition, ServiceRunState};

/// Bitmask for `SERVICE_KERNEL_DRIVER` (`0x0000_0001`).
pub const SERVICE_KERNEL_DRIVER: u32 = 0x0000_0001;
/// Bitmask for `SERVICE_FILE_SYSTEM_DRIVER` (`0x0000_0002`).
pub const SERVICE_FILE_SYSTEM_DRIVER: u32 = 0x0000_0002;
/// Bitmask for `SERVICE_WIN32_OWN_PROCESS` (`0x0000_0010`).
pub const SERVICE_WIN32_OWN_PROCESS: u32 = 0x0000_0010;
/// Bitmask for `SERVICE_INTERACTIVE_PROCESS` (`0x0000_0100`).
pub const SERVICE_INTERACTIVE_PROCESS: u32 = 0x0000_0100;
/// Startup code for `SERVICE_AUTO_START` (`0x0000_0002`).
pub const SERVICE_AUTO_START: u32 = 0x0000_0002;

/// `msidbServiceControlEventStart` (`0x001`): start service during `StartServices` on install.
pub const SERVICE_CONTROL_EVENT_INSTALL_START: u32 = 0x001;
/// `msidbServiceControlEventStop` (`0x002`): stop service during `StopServices` on install.
pub const SERVICE_CONTROL_EVENT_INSTALL_STOP: u32 = 0x002;
/// `msidbServiceControlEventDelete` (`0x008`): delete service during `DeleteServices` on install.
pub const SERVICE_CONTROL_EVENT_INSTALL_DELETE: u32 = 0x008;
/// `msidbServiceControlEventUninstallStart` (`0x010`): start service on uninstall.
pub const SERVICE_CONTROL_EVENT_UNINSTALL_START: u32 = 0x010;
/// `msidbServiceControlEventUninstallStop` (`0x020`): stop service on uninstall.
pub const SERVICE_CONTROL_EVENT_UNINSTALL_STOP: u32 = 0x020;
/// `msidbServiceControlEventUninstallDelete` (`0x080`): delete service on uninstall.
pub const SERVICE_CONTROL_EVENT_UNINSTALL_DELETE: u32 = 0x080;

/// Typed row representation of an MSI `ServiceInstall` table record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceInstallRow {
    /// Primary key identifier of the `ServiceInstall` row.
    pub service_install: String,
    /// Internal service identifier (`Name` column).
    pub name: String,
    /// Human-readable service display name (`DisplayName` column).
    pub display_name: String,
    /// Win32 service type bitmask (`ServiceType` column).
    pub service_type: u32,
    /// Win32 startup mode (`StartType` column).
    pub start_type: u32,
    /// Win32 startup error severity (`ErrorControl` column).
    pub error_control: u32,
}

impl ServiceInstallRow {
    /// Converts this `ServiceInstall` row into a Win32 [`scm::ServiceDefinition`].
    ///
    /// # Arguments
    ///
    /// * `binary_path` - Resolved component target executable path.
    ///
    /// # Returns
    ///
    /// Populated [`scm::ServiceDefinition`] ready for [`ServiceControlManager::create_service`].
    #[must_use]
    pub fn to_scm_definition(&self, binary_path: impl Into<String>) -> ServiceDefinition {
        ServiceDefinition {
            name: self.name.clone(),
            display_name: (!self.display_name.is_empty()).then(|| self.display_name.clone()),
            service_type: self.service_type,
            start_type: self.start_type,
            error_control: self.error_control,
            binary_path: binary_path.into(),
        }
    }

    /// Converts this `ServiceInstall` row into a cross-platform [`DaemonServiceDefinition`].
    ///
    /// # Arguments
    ///
    /// * `exec_start` - Resolved daemon binary path on the target OS.
    ///
    /// # Returns
    ///
    /// Populated [`DaemonServiceDefinition`] for `systemd`, `launchd`, `rc.d`, `SMF`, or `SCM`.
    #[must_use]
    pub fn to_daemon_definition(&self, exec_start: impl Into<PathBuf>) -> DaemonServiceDefinition {
        let mut def = DaemonServiceDefinition::new(&self.name, exec_start);
        if !self.display_name.is_empty() {
            def = def.display_name(&self.display_name);
        }
        def.auto_start = self.start_type == SERVICE_AUTO_START;
        def.service_type = self.service_type;
        def
    }
}

/// Typed row representation of an MSI `ServiceControl` table record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceControlRow {
    /// Primary key identifier of the `ServiceControl` row.
    pub service_control: String,
    /// Target service identifier (`Name` column).
    pub name: String,
    /// Bitmask of `msidbServiceControlEvent*` flags (`Event` column).
    pub event: u32,
    /// Optional startup argument string (`Arguments` column).
    pub arguments: Option<String>,
}

/// Maps a [`TargetOs`] to its corresponding [`SupervisorType`].
///
/// # Arguments
///
/// * `target_os` - Target operating system.
///
/// # Returns
///
/// Matching [`SupervisorType`] supervisor backend.
#[must_use]
pub const fn supervisor_for_target_os(target_os: TargetOs) -> SupervisorType {
    match target_os {
        TargetOs::Linux => SupervisorType::Systemd,
        TargetOs::MacOs => SupervisorType::Launchd,
        TargetOs::FreeBsd => SupervisorType::FreeBsdRc,
        TargetOs::SunOs => SupervisorType::Smf,
        TargetOs::Windows => SupervisorType::WindowsScm,
    }
}

/// Unified evaluator and dispatcher for MSI `ServiceInstall` and `ServiceControl` actions.
#[derive(Debug, Clone, Default)]
pub struct ServiceEvaluator {
    /// Underlying state-tracked Service Control Manager.
    scm: NativeScm,
}

impl ServiceEvaluator {
    /// Creates a new [`ServiceEvaluator`] backed by an empty [`NativeScm`].
    ///
    /// # Returns
    ///
    /// Initialized [`ServiceEvaluator`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            scm: NativeScm::new(),
        }
    }

    /// Borrows the underlying [`NativeScm`] state store.
    ///
    /// # Returns
    ///
    /// Reference to [`NativeScm`].
    #[must_use]
    pub const fn scm(&self) -> &NativeScm {
        &self.scm
    }

    /// Validates an MSI `ServiceInstall` row against `target_os` capabilities.
    ///
    /// Rejects kernel/filesystem drivers (`0x01 | 0x02`), empty service names, and
    /// Win32 interactive desktop services (`0x100`) on non-Windows targets.
    ///
    /// # Arguments
    ///
    /// * `row` - Candidate [`ServiceInstallRow`] to validate.
    /// * `target_os` - Target operating system.
    ///
    /// # Returns
    ///
    /// `Ok(())` when `row` can be installed on `target_os`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `row.name` is empty, or
    /// [`MsiError::UnsupportedPlatformFeature`] if `row.service_type` requires kernel drivers
    /// or Win32 desktop session interaction on POSIX.
    pub fn validate_service_install(
        &self,
        row: &ServiceInstallRow,
        target_os: TargetOs,
    ) -> Result<()> {
        let _existing = self.scm.service_state(&row.name);
        if row.name.trim().is_empty() {
            return Err(MsiError::Validation {
                element: "ServiceInstall.Name".to_string(),
                reason: "Service name must not be empty".to_string(),
            });
        }

        if (row.service_type & (SERVICE_KERNEL_DRIVER | SERVICE_FILE_SYSTEM_DRIVER)) != 0 {
            return Err(MsiError::UnsupportedPlatformFeature {
                feature: "KernelDriver".to_string(),
                target_os,
                reason:
                    "Kernel and filesystem driver installations cannot be registered via user-mode SCM"
                        .to_string(),
            });
        }

        if target_os != TargetOs::Windows && (row.service_type & SERVICE_INTERACTIVE_PROCESS) != 0 {
            return Err(MsiError::UnsupportedPlatformFeature {
                feature: "InteractiveService".to_string(),
                target_os,
                reason: "Win32 SERVICE_INTERACTIVE_PROCESS desktop services are unsupported on POSIX supervisors".to_string(),
            });
        }

        Ok(())
    }

    /// Validates an MSI `ServiceControl` row against `target_os`.
    ///
    /// # Arguments
    ///
    /// * `row` - Candidate [`ServiceControlRow`] to validate.
    /// * `target_os` - Target operating system.
    ///
    /// # Returns
    ///
    /// `Ok(())` when `row` carries a non-empty service name and known event mask.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `row.name` is empty, or
    /// [`MsiError::UnsupportedPlatformFeature`] if `row.event` contains unknown high bits (`> 0xFF`).
    pub fn validate_service_control(
        &self,
        row: &ServiceControlRow,
        target_os: TargetOs,
    ) -> Result<()> {
        let _existing = self.scm.service_state(&row.name);
        if row.name.trim().is_empty() {
            return Err(MsiError::Validation {
                element: "ServiceControl.Name".to_string(),
                reason: "Service name must not be empty".to_string(),
            });
        }
        if row.event > 0xFF {
            return Err(MsiError::UnsupportedPlatformFeature {
                feature: "ServiceControl".to_string(),
                target_os,
                reason: format!("Unsupported ServiceControl event bitmask 0x{:X}", row.event),
            });
        }
        Ok(())
    }

    /// Installs a `ServiceInstall` row into both [`NativeScm`] and an optional [`HostSupervisorExecutor`] root.
    ///
    /// # Arguments
    ///
    /// * `row` - Validated [`ServiceInstallRow`] to install.
    /// * `binary_path` - Path to the service executable.
    /// * `target_os` - Target operating system.
    /// * `root_override` - Optional chroot/staging directory for generating supervisor unit/plist/manifest files.
    ///
    /// # Returns
    ///
    /// `Ok(())` once registered in [`NativeScm`] and staged in the target supervisor root.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if validation, SCM creation, or supervisor unit staging fails.
    pub fn apply_service_install(
        &mut self,
        row: &ServiceInstallRow,
        binary_path: &Path,
        target_os: TargetOs,
        root_override: Option<&Path>,
    ) -> Result<()> {
        self.validate_service_install(row, target_os)?;
        let scm_def = row.to_scm_definition(binary_path.to_string_lossy().into_owned());
        self.scm.create_service(&scm_def)?;

        if let Some(root) = root_override {
            let supervisor = supervisor_for_target_os(target_os);
            let daemon_def = row.to_daemon_definition(binary_path);
            let mut executor = HostSupervisorExecutor::new();
            executor.install_service(&daemon_def, supervisor, Some(root))?;
        }
        Ok(())
    }

    /// Executes `ServiceControl` start, stop, and delete events against [`NativeScm`].
    ///
    /// # Arguments
    ///
    /// * `row` - [`ServiceControlRow`] specifying target service and `Event` bitflags.
    /// * `is_uninstall` - `true` when running uninstall sequence, `false` during install.
    /// * `target_os` - Target operating system.
    ///
    /// # Returns
    ///
    /// Vector of [`ServiceControlAction`] transitions applied.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if validation or an underlying [`ServiceControlManager`] transition fails.
    pub fn apply_service_control(
        &mut self,
        row: &ServiceControlRow,
        is_uninstall: bool,
        target_os: TargetOs,
    ) -> Result<Vec<ServiceControlAction>> {
        self.validate_service_control(row, target_os)?;
        let (stop_bit, delete_bit, start_bit) = if is_uninstall {
            (
                SERVICE_CONTROL_EVENT_UNINSTALL_STOP,
                SERVICE_CONTROL_EVENT_UNINSTALL_DELETE,
                SERVICE_CONTROL_EVENT_UNINSTALL_START,
            )
        } else {
            (
                SERVICE_CONTROL_EVENT_INSTALL_STOP,
                SERVICE_CONTROL_EVENT_INSTALL_DELETE,
                SERVICE_CONTROL_EVENT_INSTALL_START,
            )
        };

        let mut applied = Vec::new();
        if (row.event & stop_bit) != 0 {
            self.scm.stop_service(&row.name)?;
            applied.push(ServiceControlAction::Stop);
        }
        if (row.event & delete_bit) != 0 {
            self.scm.delete_service(&row.name)?;
            applied.push(ServiceControlAction::Delete);
        }
        if (row.event & start_bit) != 0 {
            self.scm.start_service(&row.name)?;
            applied.push(ServiceControlAction::Start);
        }
        Ok(applied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::IoContext;

    /// Verifies `ServiceEvaluator` validation, supervisor staging across all 5 OS targets, and `NativeScm` lifecycle transitions.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if temporary staging or valid service evaluation fails.
    #[test]
    fn test_service_evaluator_unified_lifecycle() -> Result<()> {
        let mut eval = ServiceEvaluator::new();
        let tmp = tempfile::tempdir().map_err(IoContext)?;
        let bin = Path::new("/usr/sbin/acme-agent");

        let valid_row = ServiceInstallRow {
            service_install: "Svc1".to_string(),
            name: "acme-agent".to_string(),
            display_name: "Acme Agent".to_string(),
            service_type: SERVICE_WIN32_OWN_PROCESS,
            start_type: SERVICE_AUTO_START,
            error_control: 1,
        };
        crate::check_eq!(valid_row, Clone::clone(&valid_row));

        for os in [
            TargetOs::Linux,
            TargetOs::MacOs,
            TargetOs::FreeBsd,
            TargetOs::SunOs,
            TargetOs::Windows,
        ] {
            let os_root = tmp.path().join(format!("{os:?}"));
            eval.apply_service_install(&valid_row, bin, os, Some(&os_root))?;
        }
        crate::check_eq!(
            eval.scm().service_state("acme-agent"),
            Some(ServiceRunState::Stopped)
        );

        // Also apply without `root_override` and verify `to_daemon_definition` with empty `display_name`
        let minimal_row = ServiceInstallRow {
            display_name: String::new(),
            start_type: 3,
            ..valid_row.clone()
        };
        crate::check!(!minimal_row.to_daemon_definition(bin).auto_start);
        eval.apply_service_install(&minimal_row, bin, TargetOs::Linux, None)?;

        // Install start (`0x01`), install stop + delete (`0x02 | 0x08`), and uninstall events
        let ctrl_start = ServiceControlRow {
            service_control: "Ctrl1".to_string(),
            name: "acme-agent".to_string(),
            event: SERVICE_CONTROL_EVENT_INSTALL_START,
            arguments: Some("--foreground".to_string()),
        };
        crate::check_eq!(ctrl_start, Clone::clone(&ctrl_start));
        crate::check_eq!(
            eval.apply_service_control(&ctrl_start, false, TargetOs::Linux)?,
            vec![ServiceControlAction::Start]
        );
        crate::check_eq!(
            eval.scm().service_state("acme-agent"),
            Some(ServiceRunState::Running)
        );

        let ctrl_uninstall = ServiceControlRow {
            service_control: "Ctrl2".to_string(),
            name: "acme-agent".to_string(),
            event: SERVICE_CONTROL_EVENT_UNINSTALL_STOP
                | SERVICE_CONTROL_EVENT_UNINSTALL_DELETE
                | SERVICE_CONTROL_EVENT_UNINSTALL_START,
            arguments: None,
        };
        let actions = eval.apply_service_control(&ctrl_uninstall, true, TargetOs::Linux)?;
        crate::check_eq!(
            actions,
            vec![
                ServiceControlAction::Stop,
                ServiceControlAction::Delete,
                ServiceControlAction::Start
            ]
        );
        crate::check_eq!(eval.scm().service_state("acme-agent"), None);

        let ctrl_install_stop_del = ServiceControlRow {
            service_control: "Ctrl3".to_string(),
            name: "acme-agent".to_string(),
            event: SERVICE_CONTROL_EVENT_INSTALL_STOP | SERVICE_CONTROL_EVENT_INSTALL_DELETE,
            arguments: None,
        };
        crate::check_eq!(
            eval.apply_service_control(&ctrl_install_stop_del, false, TargetOs::Windows)?,
            vec![ServiceControlAction::Stop, ServiceControlAction::Delete]
        );
        Ok(())
    }

    /// Verifies `ServiceEvaluator` rejects empty names, kernel/filesystem drivers, POSIX interactive services, and invalid event masks.
    #[test]
    fn test_service_evaluator_error_branches() {
        let eval = ServiceEvaluator::default();
        assert_ne!(format!("{:?}", Clone::clone(&eval)).len(), 0);

        let empty_name = ServiceInstallRow {
            service_install: "Bad".to_string(),
            name: "   ".to_string(),
            display_name: String::new(),
            service_type: SERVICE_WIN32_OWN_PROCESS,
            start_type: 2,
            error_control: 1,
        };
        assert!(matches!(
            eval.validate_service_install(&empty_name, TargetOs::Windows),
            Err(MsiError::Validation { .. })
        ));

        for drv_flag in [SERVICE_KERNEL_DRIVER, SERVICE_FILE_SYSTEM_DRIVER] {
            let drv_row = ServiceInstallRow {
                name: "drv".to_string(),
                service_type: drv_flag,
                ..empty_name.clone()
            };
            assert!(matches!(
                eval.validate_service_install(&drv_row, TargetOs::Windows),
                Err(MsiError::UnsupportedPlatformFeature { .. })
            ));
        }

        let interactive_row = ServiceInstallRow {
            name: "ui_svc".to_string(),
            service_type: SERVICE_WIN32_OWN_PROCESS | SERVICE_INTERACTIVE_PROCESS,
            ..empty_name
        };
        assert!(eval
            .validate_service_install(&interactive_row, TargetOs::Windows)
            .is_ok());
        assert!(matches!(
            eval.validate_service_install(&interactive_row, TargetOs::Linux),
            Err(MsiError::UnsupportedPlatformFeature { .. })
        ));

        let bad_ctrl_empty = ServiceControlRow {
            service_control: "C".to_string(),
            name: String::new(),
            event: 1,
            arguments: None,
        };
        assert!(matches!(
            eval.validate_service_control(&bad_ctrl_empty, TargetOs::Linux),
            Err(MsiError::Validation { .. })
        ));

        let bad_ctrl_mask = ServiceControlRow {
            name: "svc".to_string(),
            event: 0x1000,
            ..bad_ctrl_empty
        };
        assert!(matches!(
            eval.validate_service_control(&bad_ctrl_mask, TargetOs::Linux),
            Err(MsiError::UnsupportedPlatformFeature { .. })
        ));
    }
}
