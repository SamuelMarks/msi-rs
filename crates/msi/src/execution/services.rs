//! Execution-Layer Windows Services & Daemon Evaluation Facade.
//!
//! Re-exports the unified service table rows, [`ServiceEvaluator`], and [`NativeScm`]
//! models from [`crate::platform::services`] so `InstallServices`, `StartServices`,
//! `StopServices`, and `DeleteServices` share one service control implementation.

pub use crate::platform::services::{
    supervisor_for_target_os, NativeScm, ServiceControlManager, ServiceControlRow,
    ServiceDefinition, ServiceEvaluator, ServiceInstallRow, ServiceRunState, SERVICE_AUTO_START,
    SERVICE_CONTROL_EVENT_INSTALL_DELETE, SERVICE_CONTROL_EVENT_INSTALL_START,
    SERVICE_CONTROL_EVENT_INSTALL_STOP, SERVICE_CONTROL_EVENT_UNINSTALL_DELETE,
    SERVICE_CONTROL_EVENT_UNINSTALL_START, SERVICE_CONTROL_EVENT_UNINSTALL_STOP,
    SERVICE_FILE_SYSTEM_DRIVER, SERVICE_INTERACTIVE_PROCESS, SERVICE_KERNEL_DRIVER,
    SERVICE_WIN32_OWN_PROCESS,
};
