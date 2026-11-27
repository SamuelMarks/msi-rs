//! Command-line interface argument parser providing complete parity with `msiexec.exe`.
//!
//! Grounded directly in official Microsoft Windows Installer Command-Line Options:
//! - Action modes: `/i`, `/x`, `/a`, `/f` (with repair flags), `/j` (advertise), `/p` (patch).
//! - UI levels: `/qn`, `/qb`, `/qb!`, `/qr`, `/qf`.
//! - Logging options: `/l` (flags `i,w,e,a,r,u,c,m,o,p,v,x,+,!`).
//! - Public property overrides: `PROPERTY=Value`.

mod command;
mod options;
mod types;

#[cfg(test)]
mod tests;

pub use command::{prepare_runonceex_command, split_windows_command_line, MsiexecCommand};
pub use options::MsiExecOptions;
pub use types::{
    ActionMode, AdvertiseScope, LoggingOptions, MsiExitCode, MsiexecMode, RepairFlags, UiLevel,
    ERROR_INSTALL_FAILURE, ERROR_INSTALL_USEREXIT, ERROR_SUCCESS, ERROR_SUCCESS_REBOOT_REQUIRED,
    ERROR_UNKNOWN_PRODUCT,
};
