#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
//! # msi-gui
//!
//! Interactive Desktop GUI Windowing Runtime for Windows Installer (`.msi`) packages.
//!
//! Grounded directly in Windows Installer SDK dialog unit (`DLU`) specifications and pure-Rust
//! immediate-mode rendering:
//! - Native X11 / `XQuartz` desktop window presentation blitting [`msi::ui::SoftwareBuffer`]
//!   frames via X11R6 `PutImage` and pumping real keyboard/mouse events.
//! - Deterministic `--headless`, `--script-events`, `--screenshot`, and `--dump-state` modes
//!   for reproducible CI automation and PNG documentation generation.
//! - High-fidelity `WiX` styling presets (`WixUI_Mondo`, `WixUI_InstallDir`, `WixUI_FeatureTree`,
//!   `Minimal`) via [`msi::ui::WizardTheme`].
//! - Accessible keyboard navigation (`Tab`, `Shift+Tab`, `Enter`, `Escape`) with focus ring
//!   rendering and semantic [`msi::ui::AccessibilityTree`] node publishing.

/// Runtime builders, state export, screenshot capture, and X11/headless execution drivers.
pub mod runtime;
#[cfg(test)]
mod tests;

pub use runtime::{
    apply_capture_options, create_package_runtime, create_standalone_runtime, export_runtime_state,
    run_gui, run_gui_with_options, GuiCaptureOptions,
};

use clap::{Parser, ValueEnum};
use msi::ui::{DisplayBackendType, WizardStyle};
use std::path::PathBuf;
use std::process::ExitCode;

/// CLI theme selection matching standard `WiX` wizard styling presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliTheme {
    /// Classic `WiX` Mondo multi-feature wizard layout.
    Mondo,
    /// `WiX` `InstallDir` directory-selection wizard layout.
    InstallDir,
    /// `WiX` `FeatureTree` hierarchical component tree wizard layout.
    FeatureTree,
    /// Minimal compact installer dialog layout.
    Minimal,
}

impl From<CliTheme> for WizardStyle {
    /// Converts a CLI theme flag into the corresponding [`WizardStyle`] preset.
    ///
    /// # Arguments
    ///
    /// * `t` - Selected [`CliTheme`] command-line flag variant.
    ///
    /// # Returns
    ///
    /// Corresponding [`WizardStyle`] wizard layout preset.
    fn from(t: CliTheme) -> Self {
        match t {
            CliTheme::Mondo => Self::Mondo,
            CliTheme::InstallDir => Self::InstallDir,
            CliTheme::FeatureTree => Self::FeatureTree,
            CliTheme::Minimal => Self::Minimal,
        }
    }
}

/// CLI display backend selection matching compiled [`DisplayBackendType`] targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliBackend {
    /// Native OS window presentation (X11 / `XQuartz` `PutImage` blitter with automatic headless fallback).
    #[value(alias = "x11")]
    Native,
    /// Offscreen pure-Rust CPU RGBA [`msi::ui::SoftwareBuffer`] rasterizer.
    #[value(alias = "softbuffer")]
    Software,
    /// Interactive ANSI/VT100 terminal wizard fallback.
    Tui,
}

impl From<CliBackend> for DisplayBackendType {
    /// Converts a CLI display backend flag into [`DisplayBackendType`].
    ///
    /// # Arguments
    ///
    /// * `b` - Selected [`CliBackend`] command-line flag variant.
    ///
    /// # Returns
    ///
    /// Corresponding [`DisplayBackendType`] runtime presentation target.
    fn from(b: CliBackend) -> Self {
        match b {
            CliBackend::Native => Self::NativeWindow,
            CliBackend::Software => Self::SoftwareFramebuffer,
            CliBackend::Tui => Self::TerminalTui,
        }
    }
}

/// Command-line arguments for the `msi-gui` desktop wizard binary.
#[derive(Debug, Clone, Parser, PartialEq, Eq)]
#[command(
    name = "msi-gui",
    version,
    about = "Desktop GUI Wizard & Software Framebuffer Renderer for Windows Installer (.msi) packages"
)]
pub struct GuiCli {
    /// Optional path to the target `.msi` installation package file.
    #[arg(value_name = "PACKAGE")]
    pub package: Option<PathBuf>,

    /// Visual wizard styling preset.
    #[arg(short, long, value_enum, default_value_t = CliTheme::Mondo)]
    pub theme: CliTheme,

    /// Display presentation backend (`native`, `software`, `tui`).
    #[arg(short, long, value_enum, default_value_t = CliBackend::Native)]
    pub backend: CliBackend,

    /// Explicit window width override in pixels.
    #[arg(long)]
    pub width: Option<u32>,

    /// Explicit window height override in pixels.
    #[arg(long)]
    pub height: Option<u32>,

    /// Run deterministically without opening an OS window.
    #[arg(long)]
    pub headless: bool,

    /// Semicolon- or comma-delimited input event script (e.g. `tab-next;toggle:Agree;submit`).
    #[arg(long)]
    pub script_events: Option<String>,

    /// Explicit X11 `DISPLAY` endpoint override (defaults to `$DISPLAY` when interactive).
    #[arg(long)]
    pub display: Option<String>,

    /// Activate a specific MSI dialog identifier on startup (e.g. `WelcomeDlg`, `CustomizeDlg`).
    #[arg(long)]
    pub dialog: Option<String>,

    /// Set initial determinate progress bar percentage (`0..=100`).
    #[arg(long)]
    pub progress: Option<u32>,

    /// Override the active dialog's `ActionText` status description.
    #[arg(long)]
    pub action_text: Option<String>,

    /// Append one or more real-time action telemetry lines to the progress log view.
    #[arg(long = "action-log")]
    pub action_logs: Vec<String>,

    /// Render the active dialog via [`msi::ui::SoftwareBuffer`] directly to a PNG file.
    #[arg(long)]
    pub screenshot: Option<PathBuf>,

    /// Export the evaluated dialog, control, feature tree, and property state to a text file.
    #[arg(long)]
    pub dump_state: Option<PathBuf>,
}

/// Non-generic OS argument slice runner ensuring complete branch coverage.
///
/// # Arguments
///
/// * `args` - Raw command-line argument slice including `argv[0]`.
///
/// # Returns
///
/// [`ExitCode::SUCCESS`] on clean execution or `--help`/`--version`, [`ExitCode::FAILURE`] on error.
fn run_with_os_args(args: &[std::ffi::OsString]) -> ExitCode {
    match GuiCli::try_parse_from(args) {
        Ok(cli) => run_gui(&cli),
        Err(err) => {
            if matches!(
                err.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

/// Parses an arbitrary argument iterator and runs the `msi-gui` application.
///
/// # Arguments
///
/// * `args` - Command-line argument iterator.
///
/// # Returns
///
/// Process [`ExitCode`] indicating success or failure.
#[must_use = "process exit code must be handled"]
pub fn run_with_args<I, T>(args: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString>,
{
    let os_args: Vec<std::ffi::OsString> = args.into_iter().map(Into::into).collect();
    run_with_os_args(&os_args)
}

/// Entry point of the `msi-gui` desktop wizard binary.
///
/// # Returns
///
/// Process [`ExitCode`] returned to the operating system.
#[must_use = "process exit code must be handled"]
pub fn main() -> ExitCode {
    run_with_args(std::env::args_os())
}
